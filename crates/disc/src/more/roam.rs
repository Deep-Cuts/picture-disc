//! `dev more --roam`: many short, varied attempts from the seed, for games where two long runs
//! end on a game over, a score table or a menu.

use std::collections::BTreeSet;
use std::rc::Rc;

use super::{branch_candidates, far_enough, min_apart, verify_candidate, Kept, PlayMode, PoolItem, DEAD_GAP, NEAR_GAP};
use crate::pick::{self, Error, Line, Machine, Observer, Press, Session};
use crate::pixels::Grid;
use crate::takes::{apart, Sample};

/// Short attempts the roam pass plays from the seed.
pub(super) const BRANCHES: u64 = 12;
/// Shortest and longest roam attempt (seconds): short, so most end before the player dies.
pub(super) const SECONDS: (u64, u64) = (3, 20);
/// How far a roam frame may differ from the seed: further is mostly a game over, a score table or a menu.
pub(super) const AWAY: f64 = 0.35;
/// Closer than this to a picture already kept is the same picture.
pub(super) const APART: f64 = 0.005;
/// Maximum live gameplay checks in the roam pass.
pub(super) const MAX_CHECKS: usize = 36;
/// A random walk: a direction held for a while, fire in bursts, and keys where the game takes
/// turns. The same seed presses the same.
struct Roam {
    fps: u64,
    start: u64,
    hand: &'static [&'static str; 4],
    fire: &'static str,
    mode: PlayMode,
    state: u64,
    next: u64,
}

impl Roam {
    fn new(fps: u32, start: u64, hand: &'static [&'static str; 4], fire: &'static str, mode: PlayMode, seed: u64) -> Roam {
        Roam { fps: fps as u64, start, hand, fire, mode, state: seed | 1, next: start }
    }

    /// xorshift64.
    fn roll(&mut self, n: u64) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state % n
    }
}

impl Observer for Roam {
    fn observe(&mut self, f: u64, _grid: &Rc<Grid>, _whole: Option<&Grid>, _text: &mut dyn FnMut() -> String) -> Vec<Press> {
        let at = f + 1;
        if at < self.start || at < self.next {
            return Vec::new();
        }
        if self.mode != PlayMode::Action {
            let keys = ["k:space", "k:return", "k:1", "k:2", "k:y", "k:n"];
            let roll = self.roll(16);
            let key = match roll {
                0..=7 => self.hand[roll as usize % 4],
                8..=11 => self.fire,
                _ => keys[self.roll(keys.len() as u64) as usize],
            };
            self.next = at + 15 + self.roll(self.fps);
            return vec![Press::new(at, key, 8)];
        }
        let hold = self.fps / 5 + self.roll(self.fps * 3 / 2);
        self.next = at + hold;
        let way = self.roll(5) as usize;
        let mut out = Vec::new();
        if way < 4 {
            out.push(Press::new(at, self.hand[way], hold));
        }
        match self.roll(3) {
            0 => out.push(Press::new(at, self.fire, hold)),
            1 => out.push(Press::new(at, self.fire, 8)),
            _ => {}
        }
        out
    }
}

/// A number from the takes a report already has, so each round of roam plays differently.
pub(super) fn salt(existing: &[String]) -> u64 {
    existing.iter().flat_map(|t| t.bytes()).fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// What the attempts start from.
pub(super) struct Seed<'a> {
    pub base: &'a Line,
    pub from: u64,
    pub need: usize,
    pub prefix: &'a str,
    pub salt: u64,
    pub hand: usize,
    pub mode: PlayMode,
    pub sig: &'a [u32],
    pub wordy: bool,
    pub title: Option<&'a Sample>,
    pub screens: &'a [(String, String)],
    pub width: Option<usize>,
}

/// What is kept so far, added to as attempts are checked.
pub(super) struct Found<'a> {
    pub sigs: &'a mut Vec<Vec<u32>>,
    pub seen: &'a mut BTreeSet<String>,
    pub frames: &'a mut Vec<(String, u64)>,
    pub dead: &'a mut Vec<(String, u64)>,
    pub kept: &'a mut Vec<Kept>,
    pub branches: &'a mut Vec<Line>,
}

pub(super) fn pass<M: Machine>(session: &mut Session<M>, seed: &Seed, found: &mut Found) -> Result<(), Error> {
    let fps = session.fps;
    // Every second hand beyond the one that answered gets a few of the attempts.
    let hands: Vec<usize> = (0..session.system.hands.len()).collect();
    let others: Vec<usize> = hands.into_iter().filter(|h| *h != seed.hand).collect();
    let mut pool: Vec<(PoolItem, usize)> = Vec::new();
    for n in 0..BRANCHES {
        let h = match others.get((n / 4) as usize % others.len().max(1)) {
            Some(&o) if n % 4 == 3 => o,
            _ => seed.hand,
        };
        let secs = SECONDS.0 + (SECONDS.1 - SECONDS.0) * n / (BRANCHES - 1);
        let mut line = session.fork(seed.base, seed.from, &format!("{}{}", seed.prefix, n + 1))?;
        let dice = seed.salt.wrapping_add(n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut obs = Roam::new(fps, seed.from + 1, &session.system.hands[h], pick::fire_of(session.system, h), seed.mode, dice);
        session.extend(&mut line, seed.from + secs * fps as u64, Some(&mut obs), None)?;
        for cand in branch_candidates(&line, seed.from + fps as u64 / 2, fps, seed.title, seed.width) {
            let sig = line.samples[cand.index].sig.clone();
            if apart(&sig, seed.sig) <= AWAY {
                pool.push((PoolItem { branch: n as usize, cand, sig }, h));
            }
        }
        found.branches.push(line);
    }
    let mut used = vec![false; pool.len()];
    let mut taken = vec![0usize; found.branches.len()];
    let mut checks = 0usize;
    while found.kept.len() < seed.need && checks < MAX_CHECKS {
        // The attempts with the fewest pictures first, and among them the frame furthest
        // from everything kept.
        let mut best: Option<(usize, usize, f64)> = None;
        for (i, (item, _)) in pool.iter().enumerate() {
            let line = &found.branches[item.branch];
            if used[i]
                || !far_enough(&line.name, item.cand.frame, found.frames, NEAR_GAP * fps as u64)
                || found.dead.iter().any(|(l, f)| l == &line.name && item.cand.frame.abs_diff(*f) < DEAD_GAP * fps as u64)
            {
                continue;
            }
            let d = min_apart(&item.sig, found.sigs);
            if d < APART {
                continue;
            }
            let t = taken[item.branch];
            if best.is_none_or(|(_, bt, bd)| t < bt || t == bt && d > bd + 1e-12) {
                best = Some((i, t, d));
            }
        }
        let Some((i, ..)) = best else { break };
        used[i] = true;
        let (item, h) = &pool[i];
        let line = &found.branches[item.branch];
        let (got, checked) = verify_candidate(
            session,
            line,
            &item.cand,
            *h,
            seed.mode,
            seed.sig,
            seed.wordy,
            seed.title,
            seed.screens,
            found.seen,
            found.dead,
            true,
        )?;
        checks += usize::from(checked);
        if let Some(k) = got {
            found.seen.insert(k.take.clone());
            found.sigs.push(k.sig.clone());
            found.frames.push((k.line.clone(), k.frame));
            taken[item.branch] += 1;
            found.kept.push(k);
        }
    }
    Ok(())
}
