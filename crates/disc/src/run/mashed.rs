//! A system's presses past intros and menus (System.mash), after the rules.

use super::Failure;
use crate::pick;
use crate::systems::Mash;
use crate::takes::{differ, Sample};

/// Frames a swapped disk stays out before it goes in.
const SWAP_HOLD: u64 = 30;
/// Share of a still screen that may change: a mouse pointer the presses move, a blinking cursor.
const STILL: f64 = 0.02;

/// Play the presses from power-on as the `mashed` line, offer its frames and play on from it.
/// A game on several disks gets a `prompted` line too, with the next disk put in each time the
/// screen stops changing, as at "insert disk 2": its own line, since a disk pulled out under a
/// game that didn't ask can end it. Mouse menus get a `clicked` line (System.sweep).
pub(super) fn mashed<M: pick::Machine>(
    session: &mut pick::Session<M>,
    (mash, sweep): (&Mash, Option<&Mash>),
    fps: f64,
    disks: usize,
    result: &mut pick::Picked,
    lines: &mut Vec<pick::Line>,
    screens: &[(String, String)],
) -> Result<(), Failure> {
    let frames = |seconds: f64| (seconds * fps).round_ties_even() as u64;
    let prompted = (disks > 1 && mash.swap_still > 0.0).then_some("prompted");
    let clicked = sweep.map(|c| ("clicked", c));
    let runs = std::iter::once(("mashed", mash)).chain(prompted.map(|p| (p, mash))).chain(clicked);
    for (name, mash) in runs {
        let (inputs, upto) = mash.presses(fps);
        let mut line = pick::Line::with_pressed(name, super::held(&inputs));
        session.power_on(lines.iter().find(|l| l.name == "boot"), &mut line)?;
        if name != "prompted" {
            session.extend(&mut line, upto, None, None)?;
        } else {
            // Disks 2, 3 ... then 1 again, so a wrong one is put right by the next.
            let (mut since, mut swaps) = (frames(mash.from), 0);
            while line.at < upto {
                let next = (line.at + frames(1.0)).min(upto);
                session.extend(&mut line, next, None, None)?;
                if still(&line.samples, since, frames(mash.swap_still)) {
                    swaps += 1;
                    line.press(line.at + 1, &format!("d:{}", swaps % disks + 1), SWAP_HOLD);
                    since = line.at + SWAP_HOLD;
                }
            }
        }
        pick::hand::offer(session, &line, result, frames(mash.from), frames(mash.shot))?;
        // Where the presses led to play, play on from it: a crack intro, a trainer's menu or a
        // disk prompt they got past is what the rules before didn't.
        let (on, mut on_lines) = pick::played_on(session, line, upto, frames(mash.from), screens)?;
        result.put_first(on);
        lines.append(&mut on_lines);
    }
    Ok(())
}

/// Whether the screen has stood still for the last `span` frames, all of them after `since`.
fn still(samples: &[Sample], since: u64, span: u64) -> bool {
    let Some(last) = samples.last() else { return false };
    let Some(from) = last.frame.checked_sub(span).filter(|&f| f >= since) else { return false };
    samples.iter().rev().take_while(|s| s.frame >= from).all(|s| differ(&s.sig, &last.sig) <= STILL)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk pulled out under a game that didn't ask ends it ("You MUST replace volume").
    #[test]
    fn a_disk_is_swapped_only_under_a_still_screen() {
        let sample = |frame, sig: u32| Sample { frame, bg: 0.0, detail: 0.0, colours: 2, diff: 0.0, sig: vec![sig; 100] };
        let moving: Vec<Sample> = (1..=100).map(|i| sample(i * 6, u32::from(i % 20 == 0))).collect();
        assert!(!still(&moving, 0, 300));
        let stopped: Vec<Sample> = (1..=100).map(|i| sample(i * 6, u32::from(i < 40))).collect();
        assert!(still(&stopped, 0, 300));
        assert!(!still(&stopped, 400, 300));
    }
}
