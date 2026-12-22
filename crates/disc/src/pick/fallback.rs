//! Fallbacks and surgical title/snap ranking helpers for explored systems (C64, ZX Spectrum).
//!
//! When a computer game has no separate title screen (or only a sparse monochrome prompt),
//! `title_fallback` promotes a distinct clean gameplay frame instead of emitting `title * none`.
//! When gameplay gets trapped in `title` takes or rejected as `title`/`still`/`story`,
//! `rescue_snaps` pulls clean gameplay frames back before the title fallback runs.

use super::decide::{line_of, SHOWN};
use super::explore::{BACK_AGAIN, LEVEL};
use super::*;

pub(super) const GAMEPLAY_FALLBACK: &str = "gameplay fallback";
pub(super) const SNAP_FALLBACK: &str = "fallback";

/// A sparse few-colour screen (e.g. a BASIC prompt or bare credits line), excluding Spectrum
/// tape loading screens.
pub(super) fn is_sparse_weak(t: &Take) -> bool {
    t.line != "loading" && takes::num(&t.facts, "bg").unwrap_or(0.0) >= 0.95 && takes::num(&t.facts, "colours").unwrap_or(0.0) <= 3.0
}

/// A detailed, multicoloured, mostly graphical screen rather than a plain text page.
pub(super) fn is_rich_graphical(t: &Take) -> bool {
    let glyphs = takes::num(&t.facts, "glyphs").unwrap_or(0.0);
    let filled = takes::num(&t.facts, "filled").unwrap_or(1.0).max(1.0);
    takes::num(&t.facts, "detail").unwrap_or(0.0) >= 0.05 && takes::num(&t.facts, "colours").unwrap_or(0.0) >= 4.0 && glyphs / filled < 0.40
}

/// Whether an earlier `had` title candidate is too sparse to stay ahead of rich `shown` art.
pub(super) fn demote_sparse_had(t: &Take, kept: &[Take]) -> bool {
    if t.line == "loading" {
        return false;
    }
    let detail = takes::num(&t.facts, "detail").unwrap_or(1.0);
    let bg = takes::num(&t.facts, "bg").unwrap_or(0.0);
    let colours = takes::num(&t.facts, "colours").unwrap_or(9.0);
    let sparse = detail < 0.04 && (bg >= 0.90 || colours <= 2.0);
    let earlier_colourful = detail < 0.03
        && colours <= 3.0
        && kept.iter().any(|k| {
            k.frame < t.frame
                && takes::num(&k.facts, "colours").unwrap_or(0.0) >= 8.0
                && takes::num(&k.facts, "detail").unwrap_or(0.0) > detail
        });
    (sparse && kept.iter().any(is_rich_graphical)) || earlier_colourful
}

/// A title among a walk's own takes, for a game with none: a screen turned down as a crack's
/// intro that comes back once the game was played, which an intro never does, so the crackers
/// wrote their line into the game's title; or else a take that no joystick plays on, from
/// before all that one does and unlike them.
pub(super) fn own_title(result: &mut Picked, lines: &Lines, fps: u32, plays: &dyn Fn(&Take) -> bool) -> Option<Take> {
    let on = |t: &&Take| t.kind == "snap" && t.line == "walk" && plays(t);
    let play: Vec<&Take> = result.takes.iter().filter(on).collect();
    let start = play.iter().map(|t| t.frame).min()?;
    let samples = line_of(lines, "walk");
    let unlike = |sig: &[u32]| play.iter().all(|t| apart(sig, &samples[t.index].sig) >= LEVEL);
    let back = |t: &Take| {
        let sig = &samples[t.index].sig;
        let seen = samples.iter().filter(|s| s.frame > start && apart(&s.sig, sig) < takes::VARIETY).count() as u64;
        t.frame < start && unlike(sig) && seen * SAMPLE >= fps as u64
    };
    if let Some(i) = result.rejects.iter().position(|t| t.kind == "title" && t.line == "walk" && t.reasons == ["wrong"] && back(t)) {
        let mut t = result.rejects.remove(i);
        t.reasons.clear();
        t.how = Some(BACK_AGAIN.into());
        return Some(t);
    }
    let before = |t: &Take| {
        t.kind == "snap" && t.line == "walk" && t.frame < start && !plays(t) && unlike(&samples[t.index].sig) && spectrum::named(t, fps)
    };
    let i = result.takes.iter().position(before)?;
    let mut t = result.takes.remove(i);
    (t.kind, t.how, t.source, t.score, t.moving, t.parts) = ("title", Some(SHOWN.into()), None, None, None, None);
    Some(t)
}

fn samples_of<'a>(lines: &'a Lines, name: &str) -> &'a [Sample] {
    lines.iter().find(|(n, _)| n == name).map_or(&[], |(_, s)| s.as_slice())
}

fn sig_of(lines: &Lines, t: &Take) -> Option<Vec<u32>> {
    samples_of(lines, &t.line).get(t.index).map(|s| s.sig.clone())
}

fn clean_snap_reject(t: &Take, lines: &Lines, allow_duplicate: bool) -> bool {
    if t.kind != "snap" {
        return false;
    }
    let blocked = |r: &str| matches!(r, "blank" | "unstable" | "boot" | "wrong") || (!allow_duplicate && r == "duplicate");
    if t.reasons.iter().any(|r| blocked(r)) {
        return false;
    }
    if t.facts.get("partial").and_then(Value::as_bool) == Some(true)
        || takes::truthy(t.facts.get("noise"))
        || takes::truthy(t.facts.get("utility"))
        || takes::truthy(t.facts.get("title_prompt"))
        || takes::truthy(t.facts.get("machine"))
        || t.facts.get("moved").is_some_and(|m| m["front"] == true || m["asks"] == true)
    {
        return false;
    }
    if takes::num(&t.facts, "diff").unwrap_or(0.0) >= 0.30
        || takes::num(&t.facts, "bg").unwrap_or(0.0) >= 0.95
        || takes::num(&t.facts, "colours").unwrap_or(2.0) < 2.0
    {
        return false;
    }
    let samples = samples_of(lines, &t.line);
    samples.is_empty() || t.index >= samples.len() || !takes::mid_transition(samples, t.index)
}

/// Rescue real gameplay trapped in `title` takes or rejected by logo-similarity/`still`/`story`
/// when a game has no gameplay snaps (or fewer than 2 without a distinct non-weak title), then
/// top up short games (< 4 snaps) with verified-play alternate titles or clean rejects.
pub(super) fn rescue_snaps(
    result: &mut Picked,
    lines: &Lines,
    oracle: &mut dyn Oracle,
    plays: &dyn Fn(&Take) -> bool,
) -> Result<(), Error> {
    if !result.takes.iter().any(|t| t.kind == "snap") {
        let title_count = result.takes.iter().filter(|t| t.kind == "title").count();
        let non_playing_titles = result.takes.iter().filter(|t| t.kind == "title" && !plays(t)).count();
        if title_count >= 2 {
            let mut keep_one = non_playing_titles == 0;
            for t in result.takes.iter_mut().filter(|t| t.kind == "title") {
                if plays(t) {
                    if keep_one {
                        keep_one = false;
                        continue;
                    }
                    t.kind = "snap";
                    t.source = Some(SNAP_FALLBACK);
                    t.score = Some(takes::num(&t.facts, "detail").unwrap_or(0.0));
                }
            }
        }
    }

    let has_distinct_title = result.takes.iter().any(|t| t.kind == "title" && !plays(t) && !is_sparse_weak(t));
    let mut cur_snaps = result.takes.iter().filter(|t| t.kind == "snap").count();
    if cur_snaps == 0 || (cur_snaps < 2 && !has_distinct_title) {
        let used_ids: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
        let mut snap_sigs: Vec<Vec<u32>> = result.takes.iter().filter(|t| t.kind == "snap").filter_map(|t| sig_of(lines, t)).collect();

        let mut cands: Vec<(u8, f64, f64, usize)> = Vec::new();
        for (idx, r) in result.rejects.iter().enumerate() {
            if used_ids.contains(r.id()) || !clean_snap_reject(r, lines, false) {
                continue;
            }
            let has_title = r.reasons.iter().any(|x| x == "title");
            let diff = takes::num(&r.facts, "diff").unwrap_or(1.0);
            let bg = takes::num(&r.facts, "bg").unwrap_or(1.0);
            let tier = if r.reasons.len() == 1 && has_title {
                Some(0)
            } else if has_title && r.reasons.iter().all(|x| matches!(x.as_str(), "title" | "still" | "story" | "text")) {
                Some(1)
            } else if cur_snaps == 0 && r.reasons.iter().all(|x| matches!(x.as_str(), "still" | "story")) {
                Some(2)
            } else if (cur_snaps == 0 && r.reasons.iter().all(|x| matches!(x.as_str(), "still" | "story" | "text" | "fade" | "title"))
                || cur_snaps == 1 && r.reasons == ["text"] && takes::truthy(r.facts.get("answers")))
                && diff < 0.20
                && bg < 0.90
            {
                Some(3)
            } else {
                None
            };
            if let Some(tier) = tier {
                cands.push((tier, -r.score.unwrap_or(0.0), diff, idx));
            }
        }
        if cur_snaps == 0 {
            for (idx, r) in result.rejects.iter().enumerate() {
                if used_ids.contains(r.id()) || !clean_snap_reject(r, lines, true) {
                    continue;
                }
                if r.reasons == ["duplicate"]
                    && r.line.starts_with(super::search::SEARCHED)
                    && takes::num(&r.facts, "bg").unwrap_or(1.0) < 0.90
                {
                    cands.push((4, -r.score.unwrap_or(0.0), takes::num(&r.facts, "diff").unwrap_or(1.0), idx));
                }
            }
        }
        cands.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));

        let mut promoted_idxs: BTreeSet<usize> = BTreeSet::new();
        let mut promoted: Vec<Take> = Vec::new();
        for (_, _, _, idx) in cands {
            if cur_snaps >= takes::SNAPS {
                break;
            }
            let r = &result.rejects[idx];
            let sig = sig_of(lines, r);
            if let Some(ref s) = sig {
                if snap_sigs.iter().any(|o| apart(o, s) < takes::VARIETY) {
                    continue;
                }
                snap_sigs.push(s.clone());
            }
            let mut t = r.clone();
            t.reasons.clear();
            t.source = Some(SNAP_FALLBACK);
            promoted_idxs.insert(idx);
            promoted.push(t);
            cur_snaps += 1;
        }
        if !promoted_idxs.is_empty() {
            let mut i = 0;
            result.rejects.retain(|_| {
                let keep = !promoted_idxs.contains(&i);
                i += 1;
                keep
            });
            result.takes.extend(promoted);
        }
    }

    // Step A: when still short of SNAPS, promote distinct non-rank-1 playing titles that are not
    // prompts, front screens, noise, utility, or wordy pages.
    if cur_snaps > 0 && cur_snaps < takes::SNAPS {
        let mut snap_sigs: Vec<Vec<u32>> = result.takes.iter().filter(|t| t.kind == "snap").filter_map(|t| sig_of(lines, t)).collect();
        let mut seen_first_title = false;
        for t in result.takes.iter_mut() {
            if t.kind != "title" {
                continue;
            }
            if !seen_first_title {
                seen_first_title = true;
                continue;
            }
            if cur_snaps >= takes::SNAPS {
                break;
            }
            let bad_moved = t.facts.get("moved").is_some_and(|m| m["asks"] == true || m["front"] == true);
            if t.line == "loading"
                || !plays(t)
                || bad_moved
                || takes::truthy(t.facts.get("utility"))
                || takes::truthy(t.facts.get("noise"))
                || super::search::wordy(&t.facts)
            {
                continue;
            }
            let sig = sig_of(lines, t);
            if let Some(ref s) = sig {
                if snap_sigs.iter().any(|o| apart(o, s) < takes::VARIETY) {
                    continue;
                }
                snap_sigs.push(s.clone());
            }
            t.kind = "snap";
            t.source = Some(SNAP_FALLBACK);
            t.score = Some(takes::num(&t.facts, "detail").unwrap_or(0.0));
            cur_snaps += 1;
        }
    }

    // Step B: when still short of SNAPS, check clean title/still/text rejects with oracle.answer
    // (at most 6 probes) and promote only those verified as live gameplay.
    if cur_snaps > 0 && cur_snaps < takes::SNAPS {
        let used_ids: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
        let mut snap_sigs: Vec<Vec<u32>> = result.takes.iter().filter(|t| t.kind == "snap").filter_map(|t| sig_of(lines, t)).collect();
        let has_wordy_snap = result.takes.iter().any(|t| t.kind == "snap" && super::search::wordy(&t.facts));
        let mut cands: Vec<(u8, f64, f64, usize)> = Vec::new();
        for (idx, r) in result.rejects.iter().enumerate() {
            if used_ids.contains(r.id()) || !clean_snap_reject(r, lines, false) || r.reasons.is_empty() {
                continue;
            }
            if !r.reasons.iter().all(|x| matches!(x.as_str(), "title" | "still" | "text")) {
                continue;
            }
            let diff = takes::num(&r.facts, "diff").unwrap_or(1.0);
            let bg = takes::num(&r.facts, "bg").unwrap_or(1.0);
            let colours = takes::num(&r.facts, "colours").unwrap_or(0.0);
            let wordy_ok = has_wordy_snap || !super::search::wordy(&r.facts);
            let has_text = r.reasons.iter().any(|x| x == "text");
            let tier = if r.reasons == ["title"] && wordy_ok {
                Some(0)
            } else if r.reasons == ["still"] && wordy_ok {
                Some(1)
            } else if !has_text && wordy_ok {
                Some(2)
            } else if has_text && (has_wordy_snap || (bg < 0.65 && colours >= 5.0)) {
                Some(3)
            } else {
                None
            };
            if let Some(tier) = tier {
                cands.push((tier, -r.score.unwrap_or(0.0), diff, idx));
            }
        }
        cands.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));

        let mut probes = 0usize;
        let mut promoted_idxs: BTreeSet<usize> = BTreeSet::new();
        let mut promoted: Vec<Take> = Vec::new();
        for (_, _, _, idx) in cands {
            if cur_snaps >= takes::SNAPS || probes >= 6 {
                break;
            }
            let r = &result.rejects[idx];
            let sig = sig_of(lines, r);
            if let Some(ref s) = sig {
                if snap_sigs.iter().any(|o| apart(o, s) < takes::VARIETY) {
                    continue;
                }
            }
            probes += 1;
            let Some(moved) = oracle.answer(&r.line, r.frame)? else { continue };
            if !super::explore::at_play(&moved) || moved["asks"] == true || moved["front"] == true {
                continue;
            }
            if let Some(s) = sig {
                snap_sigs.push(s);
            }
            let mut t = r.clone();
            t.reasons.clear();
            t.source = Some(SNAP_FALLBACK);
            t.facts.insert("moved".into(), moved);
            promoted_idxs.insert(idx);
            promoted.push(t);
            cur_snaps += 1;
        }
        if !promoted_idxs.is_empty() {
            let mut i = 0;
            result.rejects.retain(|_| {
                let keep = !promoted_idxs.contains(&i);
                i += 1;
                keep
            });
            result.takes.extend(promoted);
        }
    }
    Ok(())
}

/// Option A fallback: when a game has no title take (or only sparse weak monochrome prompts),
/// pick a distinct clean gameplay frame and prepend it as `title` with `how = "gameplay fallback"`.
pub(super) fn title_fallback(
    result: &mut Picked,
    lines: &Lines,
    oracle: &mut dyn Oracle,
    screens: &[(String, String)],
) -> Result<(), Error> {
    let needs_fallback =
        !result.takes.iter().any(|t| t.kind == "title") || result.takes.iter().filter(|t| t.kind == "title").all(is_sparse_weak);
    if !needs_fallback {
        return Ok(());
    }

    let used_ids: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();

    // Source 1: clean snap reject (zero extra emulation).
    let mut best: Option<((u8, f64, f64), usize)> = None;
    for (idx, r) in result.rejects.iter().enumerate() {
        if used_ids.contains(r.id()) || !clean_snap_reject(r, lines, true) {
            continue;
        }
        let diff = takes::num(&r.facts, "diff").unwrap_or(1.0);
        let bg = takes::num(&r.facts, "bg").unwrap_or(1.0);
        let prio = if r.reasons.iter().any(|x| x == "duplicate") {
            Some(0)
        } else if r.reasons.iter().any(|x| x == "title") {
            Some(1)
        } else if r.reasons.iter().any(|x| x == "story") {
            Some(2)
        } else if r.reasons.iter().any(|x| x == "still") {
            Some(3)
        } else if r.reasons.iter().all(|x| matches!(x.as_str(), "text" | "fade")) && diff < 0.20 && bg < 0.90 {
            Some(4)
        } else {
            None
        };
        let Some(prio) = prio else { continue };
        let key = (prio, -r.score.unwrap_or(0.0), diff);
        let better = best.is_none_or(|(b, _)| key.0 < b.0 || (key.0 == b.0 && (key.1 < b.1 || (key.1 == b.1 && key.2 < b.2))));
        if better {
            best = Some((key, idx));
        }
    }

    let chosen = if let Some((_, idx)) = best {
        let mut t = result.rejects.remove(idx);
        t.kind = "title";
        t.how = Some(GAMEPLAY_FALLBACK.into());
        t.reasons.clear();
        t.source = None;
        t.score = None;
        t.moving = None;
        t.parts = None;
        Some(t)
    } else if let Some(first_snap) = result.takes.iter().find(|t| t.kind == "snap") {
        // Source 2: nearby settled distinct frame on the rank-1 snap's line.
        let snap_line = first_snap.line.clone();
        let snap_frame = first_snap.frame;
        let snap_frames: Vec<u64> = result.takes.iter().filter(|t| t.kind == "snap" && t.line == snap_line).map(|t| t.frame).collect();
        let samples = samples_of(lines, &snap_line);
        let mut cands: Vec<(u64, usize)> = samples
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                s.diff <= 0.15
                    && !s.blank()
                    && s.colours >= 2
                    && !takes::mid_transition(samples, *i)
                    && snap_frames.iter().all(|&f| s.frame.abs_diff(f) >= 18)
            })
            .map(|(i, s)| (s.frame.abs_diff(snap_frame), i))
            .collect();
        cands.sort_by_key(|&(d, i)| (d, i));

        let mut picked = None;
        for (_, i) in cands.into_iter().take(6) {
            let s = &samples[i];
            let mut facts = oracle.look(&snap_line, s.frame)?;
            let id = facts.get("take").and_then(Value::as_str).unwrap_or("");
            if id.is_empty()
                || used_ids.contains(id)
                || facts.get("repeats").and_then(Value::as_bool) == Some(false)
                || takes::known_screen(&facts, screens).is_some()
                || takes::crack_intro(&facts)
                || takes::truthy(facts.get("noise"))
                || takes::truthy(facts.get("utility"))
                || takes::truthy(facts.get("title_prompt"))
            {
                continue;
            }
            facts.insert("bg".into(), float(s.bg));
            facts.insert("detail".into(), float(s.detail));
            facts.insert("colours".into(), s.colours.into());
            facts.insert("diff".into(), float(s.diff));
            facts.insert("alone".into(), true.into());
            picked = Some(Take {
                kind: "title",
                line: snap_line.clone(),
                index: i,
                frame: s.frame,
                how: Some(GAMEPLAY_FALLBACK.into()),
                score: None,
                moving: None,
                parts: None,
                source: None,
                facts,
                rank: 0,
                reasons: Vec::new(),
            });
            break;
        }
        picked
    } else {
        None
    };

    if let Some(t) = chosen {
        result.takes.insert(0, t);
        let mut seen_titles = 0;
        result.takes.retain(|take| {
            if take.kind != "title" {
                return true;
            }
            seen_titles += 1;
            seen_titles <= takes::TITLES_SHOWN
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn mk_take(kind: &'static str, id: &str, frame: u64, index: usize, bg: f64, colours: u64, detail: f64, reasons: &[&str]) -> Take {
        let mut facts = Facts::new();
        facts.insert("take".into(), id.into());
        facts.insert("bg".into(), float(bg));
        facts.insert("colours".into(), colours.into());
        facts.insert("detail".into(), float(detail));
        facts.insert("diff".into(), float(0.01));
        facts.insert("glyphs".into(), 0.into());
        facts.insert("filled".into(), 100.into());
        Take {
            kind,
            line: "walk".into(),
            index,
            frame,
            how: Some("shown".into()),
            score: Some(0.5),
            moving: Some(true),
            parts: None,
            source: Some("played"),
            facts,
            rank: 1,
            reasons: reasons.iter().map(|s| s.to_string()).collect(),
        }
    }

    struct DummyOracle {
        looks: BTreeMap<u64, Facts>,
        answers: BTreeMap<u64, Value>,
    }

    impl Oracle for DummyOracle {
        fn probe(&mut self, _: u64) -> Result<Vec<u32>, Error> {
            unreachable!()
        }
        fn play_from(&mut self, _: u64) -> Result<Samples, Error> {
            unreachable!()
        }
        fn land(&mut self, _: u64) -> Result<Samples, Error> {
            unreachable!()
        }
        fn menus(&mut self, _: u64) -> Result<Option<Samples>, Error> {
            unreachable!()
        }
        fn poke(&mut self, _: &str, _: usize) -> Result<bool, Error> {
            unreachable!()
        }
        fn effect(&mut self, _: &Press) -> Result<Option<f64>, Error> {
            unreachable!()
        }
        fn answer(&mut self, _: &str, frame: u64) -> Result<Option<Value>, Error> {
            Ok(self.answers.get(&frame).cloned())
        }
        fn look(&mut self, _: &str, frame: u64) -> Result<Facts, Error> {
            Ok(self.looks.get(&frame).cloned().unwrap_or_default())
        }
        fn intro(&mut self, _: &str, _: u64) -> Result<bool, Error> {
            Ok(false)
        }
    }

    #[test]
    fn sparse_weak_and_demote_sparse_had_work() {
        let sparse = mk_take("title", "t1", 100, 0, 0.96, 2, 0.02, &[]);
        let loading = Take { line: "loading".into(), ..sparse.clone() };
        let rich = mk_take("title", "t2", 200, 1, 0.40, 8, 0.15, &[]);
        assert!(is_sparse_weak(&sparse));
        assert!(!is_sparse_weak(&loading));
        assert!(!is_sparse_weak(&rich));
        assert!(demote_sparse_had(&sparse, std::slice::from_ref(&rich)));
        assert!(!demote_sparse_had(&loading, &[rich]));
        assert!(!demote_sparse_had(&sparse, &[]));
        // Earlier colourful kept screen demotes a later low-colour low-detail had title.
        let mut had_late = mk_take("title", "t3", 300, 2, 0.60, 3, 0.023, &[]);
        had_late.line = "walk".into();
        let kept_early = mk_take("title", "k1", 150, 1, 0.95, 16, 0.038, &[]);
        assert!(demote_sparse_had(&had_late, &[kept_early]));
        let mut kept_after = mk_take("title", "k2", 400, 1, 0.95, 16, 0.038, &[]);
        kept_after.frame = 400;
        assert!(!demote_sparse_had(&had_late, &[kept_after]));
    }

    #[test]
    fn rescue_snaps_promotes_title_reject_over_still_and_skips_bad() {
        let sig_a = vec![1u32; 100];
        let sig_b = vec![2u32; 100];
        let samples = vec![
            Sample { frame: 60, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig_a.clone() },
            Sample { frame: 120, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig_b },
            Sample { frame: 180, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig_a },
        ];
        let lines = vec![("walk".into(), Rc::new(samples))];
        let mut res = Picked {
            rejects: vec![
                mk_take("snap", "bad_blank", 60, 0, 0.5, 6, 0.2, &["blank", "title"]),
                mk_take("snap", "good_title_rej", 120, 1, 0.5, 6, 0.2, &["title"]),
                mk_take("snap", "still_rej", 180, 2, 0.5, 6, 0.2, &["still"]),
            ],
            ..Picked::default()
        };
        let mut oracle = DummyOracle { looks: BTreeMap::new(), answers: BTreeMap::new() };
        rescue_snaps(&mut res, &lines, &mut oracle, &|_| false).expect("ok");
        let snaps: Vec<&str> = res.takes.iter().filter(|t| t.kind == "snap").map(|t| t.id()).collect();
        assert_eq!(snaps, ["good_title_rej", "still_rej"]);
        assert!(res.takes.iter().all(|t| t.source == Some(SNAP_FALLBACK)));
    }

    #[test]
    fn title_fallback_prefers_duplicate_and_skips_real_title_and_crack_intro() {
        let mut res = Picked {
            takes: vec![mk_take("snap", "s1", 600, 0, 0.5, 6, 0.2, &[])],
            rejects: vec![
                mk_take("snap", "blank_dup", 612, 1, 0.98, 2, 0.01, &["duplicate", "blank"]),
                mk_take("snap", "story_rej", 624, 2, 0.5, 6, 0.2, &["story"]),
                mk_take("snap", "good_dup", 636, 3, 0.5, 6, 0.2, &["duplicate"]),
            ],
            ..Picked::default()
        };
        let mut partial_dup = mk_take("snap", "partial_dup", 648, 4, 0.5, 6, 0.2, &["duplicate"]);
        partial_dup.facts.insert("partial".into(), true.into());
        res.rejects.push(partial_dup);

        let mut oracle = DummyOracle { looks: BTreeMap::new(), answers: BTreeMap::new() };
        let empty = Lines::new();
        title_fallback(&mut res, &empty, &mut oracle, &[]).expect("ok");
        assert_eq!(res.takes[0].kind, "title");
        assert_eq!(res.takes[0].id(), "good_dup");
        assert_eq!(res.takes[0].how.as_deref(), Some(GAMEPLAY_FALLBACK));
        assert_ne!(res.takes[0].id(), "s1");

        // Does not overwrite a real non-weak title.
        let mut with_title = Picked {
            takes: vec![mk_take("title", "real_t", 120, 0, 0.4, 8, 0.2, &[]), mk_take("snap", "s1", 600, 1, 0.5, 6, 0.2, &[])],
            rejects: vec![mk_take("snap", "good_dup", 636, 2, 0.5, 6, 0.2, &["duplicate"])],
            ..Picked::default()
        };
        title_fallback(&mut with_title, &empty, &mut oracle, &[]).expect("ok");
        assert_eq!(with_title.takes[0].id(), "real_t");

        // Source 2 skips crack intro and noise frames and accepts sparse multicolour frames.
        let samples = vec![
            Sample { frame: 600, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: vec![1; 10] },
            Sample { frame: 624, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: vec![2; 10] },
            Sample { frame: 648, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: vec![3; 10] },
            Sample { frame: 672, bg: 0.98, detail: 0.02, colours: 8, diff: 0.01, sig: vec![4; 10] },
        ];
        let lines = vec![("walk".into(), Rc::new(samples))];
        let mut intro_facts = Facts::new();
        intro_facts.insert("take".into(), "intro_t".into());
        intro_facts.insert("repeats".into(), true.into());
        intro_facts.insert("words".into(), json!(["CRACKED"]));
        let mut noise_facts = Facts::new();
        noise_facts.insert("take".into(), "noise_t".into());
        noise_facts.insert("repeats".into(), true.into());
        noise_facts.insert("noise".into(), true.into());
        let mut clean_facts = Facts::new();
        clean_facts.insert("take".into(), "clean_s2".into());
        clean_facts.insert("repeats".into(), true.into());
        let mut oracle2 =
            DummyOracle { looks: BTreeMap::from([(624, intro_facts), (648, noise_facts), (672, clean_facts)]), answers: BTreeMap::new() };
        let mut res2 = Picked { takes: vec![mk_take("snap", "s1", 600, 0, 0.5, 6, 0.2, &[])], ..Picked::default() };
        title_fallback(&mut res2, &lines, &mut oracle2, &[]).expect("ok");
        assert_eq!(res2.takes[0].kind, "title");
        assert_eq!(res2.takes[0].id(), "clean_s2");
        assert_eq!(res2.takes[0].how.as_deref(), Some(GAMEPLAY_FALLBACK));
    }

    #[test]
    fn rescue_snaps_covers_round3_cases() {
        let lines = Lines::new();
        let mut oracle = DummyOracle { looks: BTreeMap::new(), answers: BTreeMap::new() };
        // Tier 3 with fade+title+still when cur_snaps == 0.
        let mut r0 =
            Picked { rejects: vec![mk_take("snap", "fts", 100, 0, 0.5, 4, 0.08, &["fade", "title", "still"])], ..Picked::default() };
        rescue_snaps(&mut r0, &lines, &mut oracle, &|_| false).expect("ok");
        assert_eq!(r0.takes.len(), 1);
        assert_eq!(r0.takes[0].id(), "fts");

        // Tier 4 clean duplicate on searched* when cur_snaps == 0.
        let mut dup = mk_take("snap", "dup_s", 200, 0, 0.5, 6, 0.1, &["duplicate"]);
        dup.line = "searched1".into();
        let mut r_dup = Picked { rejects: vec![dup], ..Picked::default() };
        rescue_snaps(&mut r_dup, &lines, &mut oracle, &|_| false).expect("ok");
        assert_eq!(r_dup.takes.len(), 1);
        assert_eq!(r_dup.takes[0].id(), "dup_s");

        // cur_snaps == 1 allows answers == true text reject.
        let mut txt = mk_take("snap", "ans_txt", 300, 0, 0.4, 7, 0.14, &["text"]);
        txt.facts.insert("answers".into(), true.into());
        let mut r1 = Picked { takes: vec![mk_take("snap", "s1", 100, 0, 0.5, 6, 0.2, &[])], rejects: vec![txt], ..Picked::default() };
        rescue_snaps(&mut r1, &lines, &mut oracle, &|_| false).expect("ok");
        assert_eq!(r1.takes.iter().filter(|t| t.kind == "snap").count(), 2);
    }

    #[test]
    fn rescue_snaps_step_a_and_step_b_top_up_short_games() {
        let sig = |v: u32| vec![v; 100];
        let samples = vec![
            Sample { frame: 60, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig(1) },
            Sample { frame: 120, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig(2) },
            Sample { frame: 180, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig(3) },
            Sample { frame: 240, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig(4) },
            Sample { frame: 300, bg: 0.5, detail: 0.2, colours: 6, diff: 0.01, sig: sig(5) },
        ];
        let lines = vec![("walk".into(), Rc::new(samples))];
        let playing = json!({"moved": [[80, 60, 0.01], [80, 60, 0.01], [0, 0, 0.0], [0, 0, 0.0]], "alone": 80, "hand": 0});
        let still = json!({"moved": [[0, 0, 0.0], [0, 0, 0.0], [0, 0, 0.0], [0, 0, 0.0]], "alone": 0, "hand": 0});
        let mut t2 = mk_take("title", "play_t2", 120, 1, 0.5, 6, 0.2, &[]);
        t2.facts.insert("moved".into(), playing.clone());
        let mut res = Picked {
            takes: vec![mk_take("title", "real_t1", 60, 0, 0.4, 8, 0.2, &[]), t2, mk_take("snap", "s1", 180, 2, 0.5, 6, 0.2, &[])],
            rejects: vec![
                mk_take("snap", "rej_play", 240, 3, 0.5, 6, 0.2, &["title"]),
                mk_take("snap", "rej_dead", 300, 4, 0.5, 6, 0.2, &["still"]),
            ],
            ..Picked::default()
        };
        let mut oracle = DummyOracle { looks: BTreeMap::new(), answers: BTreeMap::from([(240, playing), (300, still)]) };
        let plays = |t: &Take| t.facts.get("moved").is_some_and(super::super::explore::at_play);
        rescue_snaps(&mut res, &lines, &mut oracle, &plays).expect("ok");
        let snaps: Vec<&str> = res.takes.iter().filter(|t| t.kind == "snap").map(|t| t.id()).collect();
        assert_eq!(snaps, ["play_t2", "s1", "rej_play"]);
        assert!(res.rejects.iter().any(|r| r.id() == "rej_dead"));
        assert!(!res.rejects.iter().any(|r| r.id() == "rej_play"));
    }

    #[test]
    fn clean_snap_reject_blocks_prompt_machine_and_front_screens() {
        let lines = Lines::new();
        let base = mk_take("snap", "base", 100, 0, 0.5, 6, 0.2, &["title"]);
        assert!(clean_snap_reject(&base, &lines, false));

        for flag in ["title_prompt", "machine"] {
            let mut t = base.clone();
            t.facts.insert(flag.into(), true.into());
            assert!(!clean_snap_reject(&t, &lines, false), "{flag}");
        }
        for key in ["front", "asks"] {
            let mut t = base.clone();
            t.facts.insert("moved".into(), json!({ key: true }));
            assert!(!clean_snap_reject(&t, &lines, false), "moved.{key}");
        }
    }
}
