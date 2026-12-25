//! Pictures chosen by eye: the frames a script names as its title and gameplay.
//!
//! The rules can't play every game. A person (or whoever wrote the script) who has seen the
//! frames names them, and they are kept in place of what the rules would pick of that kind. They
//! are rendered and checked as any take: one that doesn't render again the same is turned down.

use super::*;

/// What a take chosen by a script says of how it was found.
pub const BY_HAND: &str = "by hand";

fn by_hand<M: Machine>(session: &mut Session<M>, line: &Line, kind: &'static str, rank: usize, frame: u64) -> Result<Take, Error> {
    let gone = || Error::Other(format!("ValueError: the script's {kind} frame {frame} isn't one it ran to"));
    let index = *line.index.get(&frame).ok_or_else(gone)?;
    let s = &line.samples[index];
    let mut facts = session.look(line, frame)?;
    facts.insert("bg".into(), float(s.bg));
    facts.insert("detail".into(), float(s.detail));
    facts.insert("colours".into(), s.colours.into());
    facts.insert("diff".into(), float(s.diff));
    let reasons = if facts.get("repeats") == Some(&Value::Bool(false)) { vec!["unstable".to_string()] } else { Vec::new() };
    Ok(Take {
        kind,
        line: line.name.clone(),
        index,
        frame,
        how: Some(BY_HAND.into()),
        score: None,
        moving: None,
        parts: None,
        source: (kind == "snap").then(|| source(&line.name)),
        facts,
        rank,
        reasons,
    })
}

/// What a take of the mashed line (System.mash) says of how it was found, and why it isn't a pick.
pub const MASHED: &str = "mashed";

/// Frames later a picture that didn't render the same again is looked for.
const LATER: u64 = 2 * SAMPLE;

/// Offer a mashed line's frames, one every `every` from `from`, among the rejects: whoever judges
/// the game sees them, and none is a pick before that. The rules can't tell play on such a line:
/// no direction is ever held, so a screen of play holds still or goes on by itself.
pub fn offer<M: Machine>(session: &mut Session<M>, line: &Line, picked: &mut Picked, from: u64, every: u64) -> Result<(), Error> {
    let mut frame = from.next_multiple_of(SAMPLE);
    while frame <= line.at {
        let mut at = frame;
        let mut t = by_hand(session, line, "snap", 1, at)?;
        if !t.reasons.is_empty() && at + LATER <= line.at {
            at += LATER;
            t = by_hand(session, line, "snap", 1, at)?;
        }
        t.how = Some(MASHED.into());
        if t.reasons.is_empty() {
            t.reasons = vec![MASHED.to_string()];
        }
        if !picked.takes.iter().chain(&picked.rejects).any(|have| have.id() == t.id()) {
            picked.rejects.push(t);
        }
        frame = (frame + every.max(1)).next_multiple_of(SAMPLE);
    }
    Ok(())
}

/// Put the frames a script names in `picked`: in place of the rules' own of that kind, or with
/// `beside` in front of them.
pub fn choose<M: Machine>(
    session: &mut Session<M>,
    line: &Line,
    picked: &mut Picked,
    kind: &'static str,
    frames: &[u64],
    beside: bool,
) -> Result<(), Error> {
    if !beside {
        picked.takes.retain(|t| t.kind != kind);
        picked.rejects.retain(|t| t.kind != kind);
    }
    let (mut kept, mut turned_down): (Vec<Take>, Vec<Take>) = Default::default();
    for &frame in frames {
        let t = by_hand(session, line, kind, 1 + kept.len(), frame)?;
        if t.reasons.is_empty() { &mut kept } else { &mut turned_down }.push(t);
    }
    // A picture named as the title and as gameplay is the title.
    let title = |id: &str| picked.takes.iter().any(|t| t.kind == "title" && t.how.as_deref() == Some(BY_HAND) && t.id() == id);
    if kind != "title" {
        kept.retain(|k| !title(k.id()));
    }
    // The same picture may be among the rules' own, of either kind.
    picked.takes.retain(|t| !kept.iter().any(|k| k.id() == t.id()));
    picked.takes.splice(0..0, kept);
    picked.rejects.extend(turned_down);
    picked.takes.sort_by_key(|t| t.kind != "title");
    for (rank, t) in picked.takes.iter_mut().filter(|t| t.kind == kind).enumerate() {
        t.rank = rank + 1;
    }
    let kept: Vec<String> = picked.takes.iter().map(|t| t.id().to_string()).collect();
    picked.rejects.retain(|t| !kept.iter().any(|k| k == t.id()));
    Ok(())
}
