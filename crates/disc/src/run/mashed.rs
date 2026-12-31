//! A system's presses past intros and menus (System.mash), after the rules.

use super::Failure;
use crate::pick;
use crate::systems::Mash;

/// Play the presses from power-on as the `mashed` line, offer its frames and play on from it.
/// A game on several disks gets a `swapped` line too, with the next disk put in along the way:
/// its own line, since a disk pulled out under a game that didn't ask can end it.
pub(super) fn mashed<M: pick::Machine>(
    session: &mut pick::Session<M>,
    mash: &Mash,
    fps: f64,
    disks: usize,
    result: &mut pick::Picked,
    lines: &mut Vec<pick::Line>,
    screens: &[(String, String)],
) -> Result<(), Failure> {
    let frames = |seconds: f64| (seconds * fps).round_ties_even() as u64;
    let swapped = (disks > 1 && mash.swap_every > 0).then_some(("swapped", disks));
    for (name, disks) in std::iter::once(("mashed", 1)).chain(swapped) {
        let (inputs, upto) = mash.presses(fps, disks);
        let mut line = pick::Line::with_pressed(name, super::held(&inputs));
        session.power_on(lines.iter().find(|l| l.name == "boot"), &mut line)?;
        session.extend(&mut line, upto, None, None)?;
        pick::hand::offer(session, &line, result, frames(mash.from), frames(mash.shot))?;
        // Where the presses led to play, play on from it: a crack intro, a trainer's menu or a
        // disk prompt they got past is what the rules before didn't.
        let (on, mut on_lines) = pick::played_on(session, line, upto, frames(mash.from), screens)?;
        result.put_first(on);
        lines.append(&mut on_lines);
    }
    Ok(())
}
