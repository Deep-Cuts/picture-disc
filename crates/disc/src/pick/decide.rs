//! Deciding the takes from what the pickers were told: no core here, only an Oracle to ask,
//! which is a live session or a fixture (pick.rs).

use super::*;
use crate::crack::Emptied;

/// A line's samples, shared between the line and the pickers.
pub type Samples = Rc<Vec<Sample>>;

/// What the pickers ask the core, live or read back from a fixture.
pub trait Oracle {
    /// The signature a Start probe from state t ends on.
    fn probe(&mut self, t: u64) -> Result<Vec<u32>, Error> {
        Err(missing(format!("probe {t}")))
    }
    /// Play from state `branch` (Start, then the pad policy): the played line's samples.
    fn play_from(&mut self, branch: u64) -> Result<Samples, Error> {
        Err(missing(format!("play from {branch}")))
    }
    /// The samples of the line Start leads to from state t.
    fn land(&mut self, t: u64) -> Result<Samples, Error> {
        Err(missing(format!("land from {t}")))
    }
    /// The samples of the line pressed through the menus from state t (Session::menus), on a
    /// system whose titles may be behind one (System.menus).
    fn menus(&mut self, _t: u64) -> Result<Option<Samples>, Error> {
        Ok(None)
    }
    /// Whether the Start probe's pick stays the first title (System.title_first).
    fn title_first(&self) -> bool {
        false
    }
    /// Whether the system draws on a vector CRT (System.vector).
    fn vector(&self) -> bool {
        false
    }
    /// How many cells across a signature is, when known.
    fn sig_width(&self) -> Option<usize> {
        None
    }
    fn poke(&mut self, line: &str, index: usize) -> Result<bool, Error>;
    /// What the pad does from a frame (Session::answer_at), on a system searched for play
    /// (System.search).
    fn answer(&mut self, _line: &str, _frame: u64) -> Result<Option<Value>, Error> {
        Ok(None)
    }
    /// The next screen of play a search from state t finds (Session::hunt): its line, the
    /// line's samples, the frame it was found on, and how much of it goes on as play.
    fn search(&mut self, _t: u64, _reach: bool) -> Result<Option<(String, Samples, u64, f64)>, Error> {
        Ok(None)
    }
    /// Whether a walk that lacks a picture is looked past for it (System.explore, explore.rs).
    fn explores(&self) -> bool {
        false
    }
    /// The next screen of play a search over the walk's screens finds (Session::quest).
    fn explore(&mut self, _reach: bool, _title: u64) -> Result<Option<Searched>, Error> {
        Ok(None)
    }
    /// Poke with System.play_pokes too from here on: the title is settled.
    fn widen(&mut self) {}
    fn effect(&mut self, press: &Press) -> Result<Option<f64>, Error> {
        Err(missing(format!("effect {}", press.frame)))
    }
    fn look(&mut self, line: &str, frame: u64) -> Result<Facts, Error>;
    /// Whether a frame shows a crack intro (takes::crack_intro).
    fn intro(&mut self, _line: &str, _frame: u64) -> Result<bool, Error> {
        Ok(false)
    }
    /// Whether a sample's screen was a program of its own, written over when it was left
    /// (crack::emptied).
    fn emptied(&mut self, _line: &str, _index: usize) -> Option<crate::crack::Emptied> {
        None
    }
    /// What the frames run from here on are for (Session::phase).
    fn phase(&mut self, _name: &'static str) {}
}

/// What a search past a walk found (Oracle::explore): its line, the line's samples, the frame
/// it was found on, how much of it goes on as play, and whether it is an adventure's page.
pub type Searched = (String, Samples, u64, f64, bool);

/// Lines by name, in the order they were made.
pub type Lines = Vec<(String, Samples)>;

/// Cells a flashing cursor changes: a screen that differs from another by no more is the same.
const CURSOR: usize = 6;

/// Whether two signatures are of the same picture, a flashing cursor aside.
fn alike(a: &[u32], b: &[u32]) -> bool {
    a.iter().zip(b).filter(|(x, y)| x != y).count() <= CURSOR
}

/// A sample of each stretch from `from` that held still for `stands` frames, latest first: the
/// first that far into it, before anything more is typed. The line's last sample when none did.
fn stood(samples: &[Sample], from: u64, stands: u64) -> Vec<usize> {
    let mut out = Vec::new();
    let (mut start, mut taken) = (0, false);
    for (i, sample) in samples.iter().enumerate() {
        if !alike(&samples[start].sig, &sample.sig) {
            (start, taken) = (i, false);
        }
        if !taken && sample.frame >= from && sample.frame - samples[start].frame >= stands {
            out.push(i);
            taken = true;
        }
    }
    out.reverse();
    if out.is_empty() && !samples.is_empty() {
        out.push(samples.len() - 1);
    }
    out
}

pub(super) fn line_of<'a>(lines: &'a Lines, name: &str) -> &'a Samples {
    &lines.iter().find(|(n, _)| n == name).expect("a line the pickers made").1
}

/// How a title was found that another program was unpacked over (crack::emptied).
const EMPTIED: &str = "unpacked over";
/// How a title was found that is an intro passed over before, come round again.
const AGAIN: &str = "intro again";
/// Screens of crack intros passed over on the way to a title, at most: a dump has one or two and
/// a trainer's menu, but one that moves comes round again until a key leaves it.
const INTROS: usize = 8;

/// A take, kept or turned down: where it is, how it was found or scored, its facts, and
/// its rank (kept) or reasons (turned down).
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub kind: &'static str,
    pub line: String,
    pub index: usize,
    pub frame: u64,
    pub how: Option<String>,
    pub score: Option<f64>,
    pub moving: Option<bool>,
    pub parts: Option<Facts>,
    pub source: Option<&'static str>,
    pub facts: Facts,
    pub rank: usize,
    pub reasons: Vec<String>,
}

impl Take {
    pub fn id(&self) -> &str {
        self.facts.get("take").and_then(Value::as_str).unwrap_or("")
    }

    pub fn reason(&self) -> &str {
        self.reasons.first().map_or("", String::as_str)
    }
}

/// How a title was found that a line held for a second or more (probe::shown).
pub const SHOWN: &str = "shown";

/// A place a title may be: the line, the sample, how it was found, and whether it is a
/// spare (looked at only while no picture passed before it).
#[derive(Clone, Debug)]
pub struct Found {
    pub line: String,
    pub index: usize,
    pub how: String,
    pub spare: bool,
    /// What is known of it before it is rendered (menu_titles).
    pub facts: Facts,
}

/// Down the candidates best first, keeping takes by the rules and the variety rule (design
/// section 7) and reporting the best of what the rules turned down.
///
/// `lines` gives each line's samples, `poke(line, index)` whether a frame answers the pad,
/// `look(line, frame)` a rendered take's facts (Session::look), `screens` the known bad screens.
pub struct Walk<'a> {
    lines: &'a Lines,
    fps: u32,
    screens: &'a [(String, String)],
    /// A poke that answers found what changed wasn't words (decide_line).
    pictures: bool,
    /// What a gameplay frame must do for the pad.
    pub(super) asks: Asks,
    /// Gameplay takes kept at most.
    pub(super) most_snaps: usize,
    /// Frames tried on the pad at most.
    pub(super) pokes: usize,
    /// Keep a frame of few colours on one (`sparse`): a joystick was seen to play there.
    pub(super) sparse: bool,
    /// Titles kept at most.
    most: usize,
    pub titles: Vec<Take>,
    pub snaps: Vec<Take>,
    pub rejects: Vec<Take>,
    /// Rejects whose picture a title from a line of menus already is.
    told: Vec<Take>,
    pub tried: Vec<Value>,
    failed: Vec<(String, u64)>,
    /// Renders spent on rejects, by kind and reason.
    looked: HashMap<(&'static str, String), usize>,
}

/// Whether a frame nearly all one colour shows three colours or more.
pub(crate) fn sparse(facts: &Facts) -> bool {
    let n = |k: &str| takes::num(facts, k).unwrap_or(0.0);
    n("bg") >= takes::BLANK_SNAP && (3.0..takes::SPARSE as f64).contains(&n("colours"))
}

/// What a gameplay frame must do for the pad to be kept.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Asks {
    /// Differ from the frame with nothing pressed.
    Differ,
    /// Answer as play does, not only differ (search::played).
    Play,
    /// Nothing.
    Nothing,
}

impl<'a> Walk<'a> {
    pub fn new(lines: &'a Lines, fps: u32, screens: &'a [(String, String)], pictures: bool) -> Walk<'a> {
        Walk {
            lines,
            fps,
            screens,
            pictures,
            asks: Asks::Differ,
            most_snaps: takes::SNAPS,
            pokes: takes::POKES,
            sparse: false,
            most: takes::TITLES,
            titles: Vec::new(),
            snaps: Vec::new(),
            rejects: Vec::new(),
            told: Vec::new(),
            tried: Vec::new(),
            failed: Vec::new(),
            looked: HashMap::new(),
        }
    }

    fn sig(&self, t: &Take) -> &[u32] {
        &line_of(self.lines, &t.line)[t.index].sig
    }

    /// Too like each other to keep both: under VARIETY apart, or under GAP seconds apart on
    /// one line.
    fn close(&self, a: &Take, b: &Take) -> bool {
        if a.line == b.line && (a.frame.abs_diff(b.frame) as f64) < takes::GAP * self.fps as f64 {
            return true;
        }
        apart(self.sig(a), self.sig(b)) < takes::VARIETY
    }

    /// Report a turned-down take, at most REJECTS of each kind and reason, none close to one
    /// reported already.
    fn reject(&mut self, oracle: &mut dyn Oracle, mut t: Take, mut reasons: Vec<String>) -> Result<(), Error> {
        let same: Vec<&Take> = self.rejects.iter().chain(&self.told).filter(|r| r.kind == t.kind).collect();
        if same.iter().filter(|r| r.reason() == reasons[0]).count() >= takes::REJECTS || same.iter().any(|r| self.close(&t, r)) {
            return Ok(());
        }
        if !t.facts.contains_key("take") {
            let key = (t.kind, reasons[0].clone());
            let tries = self.looked.get(&key).copied().unwrap_or(0);
            if tries >= 2 * takes::REJECTS {
                return Ok(()); // renders spent on this reason; the rest are likely the same pictures
            }
            self.looked.insert(key, tries + 1);
            let seen = oracle.look(&t.line, t.frame)?;
            t.facts.extend(seen);
            let extra: Vec<String> =
                judge(&t.facts, t.kind, self.screens).into_iter().filter(|r| !reasons.iter().any(|x| x == r)).map(String::from).collect();
            reasons.extend(extra);
        }
        if self.ids(false).contains(t.id()) {
            // The very picture is in the report already. Where only a line of menus put it there,
            // and the titles are else as with none, it still takes the place it had as a reject,
            // so the others are the same.
            let shown = |k: &Take| k.kind == "title" && k.how.as_deref() == Some(SHOWN) && k.id() == t.id();
            if oracle.title_first() && t.kind == "snap" && self.titles.iter().chain(&self.rejects).any(shown) {
                t.reasons = reasons;
                self.told.push(t);
            }
            return Ok(());
        }
        t.reasons = reasons;
        self.rejects.push(t);
        Ok(())
    }

    fn ids(&self, kept_only: bool) -> BTreeSet<String> {
        let kept = self.titles.iter().chain(&self.snaps);
        let all: Box<dyn Iterator<Item = &Take>> = if kept_only { Box::new(kept) } else { Box::new(kept.chain(&self.rejects)) };
        all.map(|t| t.id().to_string()).collect()
    }

    /// Poke a frame on a line with input; None when it can't be tried (out of pokes, or
    /// within a second of a failed poke).
    fn answers(&mut self, oracle: &mut dyn Oracle, t: &Take) -> Result<Option<bool>, Error> {
        if self.failed.iter().any(|(line, f)| *line == t.line && t.frame.abs_diff(*f) <= self.fps as u64) {
            return Ok(None);
        }
        if self.tried.len() >= self.pokes {
            return Ok(None);
        }
        let ok = match self.asks {
            Asks::Differ => oracle.poke(&t.line, t.index)?,
            Asks::Play => oracle.answer(&t.line, t.frame)?.is_some_and(|m| super::search::played(&m)),
            Asks::Nothing => true,
        };
        self.tried.push(json!({"line": t.line, "frame": t.frame, "score": t.score.map_or(Value::Null, float), "answers": ok}));
        if !ok {
            self.failed.push((t.line.clone(), t.frame));
        }
        Ok(Some(ok))
    }

    fn consider(&mut self, oracle: &mut dyn Oracle, mut t: Take) -> Result<(), Error> {
        if t.line != "boot" {
            // an attract demo is taken as it is: no input made it
            let Some(ok) = self.answers(oracle, &t)? else { return Ok(()) };
            t.facts.insert("answers".into(), ok.into());
            if !ok {
                return self.reject(oracle, t, vec!["story".into()]);
            }
            if self.pictures {
                t.facts.insert("plays".into(), true.into());
            }
        }
        let seen = oracle.look(&t.line, t.frame)?;
        t.facts.extend(seen);
        if self.titles.iter().any(|k| k.id() == t.id()) {
            return self.reject(oracle, t, vec!["title".into()]);
        }
        if t.line == "boot" {
            let gap = (takes::GAP * self.fps as f64) as u64;
            let current = takes::num(&t.facts, "apart");
            let mut closest = current;
            let sig = self.sig(&t);
            for k in self.titles.iter().filter(|k| k.line == "boot") {
                let near_shown = k.frame <= t.frame && t.frame - k.frame <= gap;
                if k.how.as_deref() != Some(SHOWN) || near_shown {
                    let d = takes::title_apart(sig, self.sig(k));
                    if d < takes::APART && closest.is_none_or(|c| d < c) {
                        closest = Some(d);
                    }
                }
            }
            if closest != current {
                if let Some(d) = closest {
                    t.facts.insert("apart".into(), float(d));
                }
            }
        }
        if self.sparse && sparse(&t.facts) {
            t.facts.insert("sparse".into(), true.into());
        }
        let reasons = judge(&t.facts, "snap", self.screens);
        if reasons.is_empty() {
            self.snaps.push(t);
            Ok(())
        } else {
            self.reject(oracle, t, reasons.into_iter().map(String::from).collect())
        }
    }

    /// The pages an adventure's line stood on from `from`, latest first, as takes: each is the
    /// answer to a command, so only what makes it no page of this game's turns it down.
    pub(super) fn pages(&mut self, oracle: &mut dyn Oracle, line: &str, samples: &[Sample], from: u64, stands: u64) -> Result<(), Error> {
        let before = self.snaps.len();
        for index in stood(samples, from, stands) {
            if self.snaps.len() >= before + takes::PER_SOURCE {
                break;
            }
            self.page_at(oracle, line, samples, index)?;
        }
        Ok(())
    }

    /// The same of any frame.
    pub(super) fn page_at(&mut self, oracle: &mut dyn Oracle, line: &str, samples: &[Sample], index: usize) -> Result<(), Error> {
        let s = &samples[index];
        let mut facts = oracle.look(line, s.frame)?;
        facts.insert("bg".into(), float(s.bg));
        facts.insert("detail".into(), float(s.detail));
        facts.insert("colours".into(), s.colours.into());
        facts.insert("diff".into(), float(s.diff));
        let bad = judge(&facts, "snap", self.screens).iter().any(|r| ["unstable", "boot", "wrong"].contains(r));
        let t = Take {
            kind: "snap",
            line: line.to_string(),
            index,
            frame: s.frame,
            how: None,
            score: None,
            moving: Some(false),
            parts: None,
            source: Some(source(line)),
            facts,
            rank: 0,
            reasons: Vec::new(),
        };
        if !bad && !self.snaps.iter().any(|k| self.close(&t, k)) {
            self.snaps.push(t);
        }
        Ok(())
    }

    /// Up to SNAPS gameplay takes, best score first: no two close (VARIETY, GAP), and no
    /// more than PER_SOURCE from one source while the other has candidates left.
    pub fn snaps(&mut self, oracle: &mut dyn Oracle, judged: &[Candidate]) -> Result<(), Error> {
        let take = |c: &Candidate| Take {
            kind: "snap",
            line: c.line.clone(),
            index: c.index,
            frame: c.frame,
            how: None,
            score: Some(c.score),
            moving: Some(c.moving),
            parts: Some(c.parts.clone()),
            source: Some(source(&c.line)),
            facts: c.facts.clone(),
            rank: 0,
            reasons: Vec::new(),
        };
        let mut left: HashMap<&str, i64> = HashMap::from([("attract", 0), ("played", 0)]);
        for c in judged.iter().filter(|c| c.reasons.is_empty()) {
            *left.get_mut(source(&c.line)).expect("two sources") += 1;
        }
        let mut deferred = Vec::new();
        for c in judged {
            if self.snaps.len() >= self.most_snaps {
                break;
            }
            let t = take(c);
            if !c.reasons.is_empty() {
                self.reject(oracle, t, c.reasons.iter().map(|r| r.to_string()).collect())?;
                continue;
            }
            let src = t.source.expect("a snap's source");
            *left.get_mut(src).expect("two sources") -= 1;
            if self.snaps.iter().any(|k| self.close(&t, k)) {
                self.reject(oracle, t, vec!["duplicate".into()])?;
                continue;
            }
            let other = if src == "attract" { "played" } else { "attract" };
            if self.snaps.iter().filter(|k| k.source == Some(src)).count() >= takes::PER_SOURCE && left[other] > 0 {
                deferred.push(t);
                continue;
            }
            self.consider(oracle, t)?;
        }
        for t in deferred {
            if self.snaps.len() >= self.most_snaps {
                break;
            }
            if self.snaps.iter().any(|k| self.close(&t, k)) {
                self.reject(oracle, t, vec!["duplicate".into()])?;
                continue;
            }
            self.consider(oracle, t)?;
        }
        Ok(())
    }

    /// Up to TITLES titles from `found` ({line, index, how}, best first: the probe's or the
    /// presses' pick, the screen Start leads to, the still fallback's). A page of text is a
    /// title only when no other title passes, and then only one. A `spare` one (the screen Start
    /// leads to, the still fallback beside a pick) is looked at only while no picture has passed
    /// before it: beside a title the probe found it was a menu, a stage's card, the first screen
    /// of play or a story picture in 13 of 18 GB, GBC and NES games (2026-12-17).
    pub fn titles(&mut self, oracle: &mut dyn Oracle, found: &[Found]) -> Result<(), Error> {
        let mut passed: Vec<Take> = Vec::new();
        for f in found {
            let spare = f.spare && passed.iter().any(|t| !is_text(&t.facts, "title"));
            if spare && self.most == takes::TITLES {
                continue;
            }
            let s = &line_of(self.lines, &f.line)[f.index];
            let mut facts = f.facts.clone();
            facts.insert("bg".into(), float(s.bg));
            facts.insert("detail".into(), float(s.detail));
            facts.insert("colours".into(), s.colours.into());
            facts.insert("diff".into(), float(s.diff));
            if oracle.sig_width().is_some_and(|w| takes::framed_flat(&s.sig, w)) {
                facts.insert("flat".into(), true.into());
            }
            if oracle.vector() {
                facts.insert("vector".into(), true.into());
            }
            if f.how == EMPTIED {
                facts.insert("emptied".into(), true.into());
            }
            if f.how == AGAIN {
                facts.insert("again".into(), true.into());
            }
            if f.how == "probe" {
                facts.insert("start".into(), true.into()); // Start left it: a title, whatever its words
            }
            let mut t = Take {
                kind: "title",
                line: f.line.clone(),
                index: f.index,
                frame: s.frame,
                how: Some(f.how.clone()),
                score: None,
                moving: None,
                parts: None,
                source: None,
                facts,
                rank: 0,
                reasons: Vec::new(),
            };
            if spare {
                self.reject(oracle, t, vec!["duplicate".into()])?;
                continue;
            }
            // Screens held one after another may follow in under GAP: only the same one is close.
            let same = |k: &Take| if f.how == SHOWN { apart(self.sig(&t), self.sig(k)) < takes::VARIETY } else { self.close(&t, k) };
            if passed.iter().any(same) {
                if f.how != SHOWN {
                    self.reject(oracle, t, vec!["duplicate".into()])?;
                }
                continue;
            }
            let seen = oracle.look(&t.line, t.frame)?;
            t.facts.extend(seen);
            let mut alone = t.facts.clone();
            alone.insert("alone".into(), true.into());
            let reasons = judge(&alone, "title", self.screens);
            if !reasons.is_empty() {
                self.reject(oracle, t, reasons.into_iter().map(String::from).collect())?;
                continue;
            }
            passed.push(t);
        }
        if self.most > takes::TITLES {
            passed.sort_by(|a, b| takes::title_score(&b.facts).total_cmp(&takes::title_score(&a.facts)));
        }
        // What would be the title with no line of menus: a picture before a page of text.
        let own = |words: bool| passed.iter().position(|t| t.how.as_deref() != Some(SHOWN) && is_text(&t.facts, "title") == words);
        let first = if oracle.title_first() { own(false).or(own(true)) } else { None };
        if let Some(i) = first {
            let t = passed.remove(i);
            passed.insert(0, t);
        }
        let words: Vec<bool> = passed.iter().map(|t| is_text(&t.facts, "title")).collect();
        let pictures: Vec<usize> = (0..passed.len()).filter(|&i| !words[i] || first.is_some() && i == 0).collect();
        let keep: Vec<usize> = if pictures.is_empty() {
            (0..passed.len()).filter(|&i| words[i]).take(1).collect()
        } else {
            pictures.iter().copied().take(self.most).collect()
        };
        // Where every screen the menus led to is looked at, the likeliest page of text comes last
        // when there is room: a title drawn in the game's own font reads as one (2026-12-19).
        let room = self.most > takes::TITLES && !pictures.is_empty() && keep.len() < self.most;
        let page = (0..passed.len()).find(|i| !pictures.contains(i)).filter(|_| room);
        let mut last = None;
        for (i, mut t) in passed.into_iter().enumerate() {
            // A page of text kept beside pictures is judged as one that stands alone.
            let alone = pictures.is_empty() || words[i] && (keep.contains(&i) || page == Some(i));
            t.facts.insert("alone".into(), alone.into());
            if keep.contains(&i) {
                self.titles.push(t);
            } else if page == Some(i) {
                last = Some(t);
            } else if words[i] {
                self.reject(oracle, t, vec!["text".into()])?;
            }
            // a third picture passed too: not bad, just past the two titles kept
        }
        self.titles.extend(last);
        Ok(())
    }

    /// The kept takes, ranked, and the rejects whose pictures weren't kept.
    pub fn result(&self) -> (Vec<Take>, Vec<Take>) {
        let mut out = Vec::new();
        for kind in [&self.titles, &self.snaps] {
            for (rank, t) in kind.iter().enumerate() {
                out.push(Take { rank: rank + 1, ..t.clone() });
            }
        }
        let kept = self.ids(true);
        (out, self.rejects.iter().filter(|r| !kept.contains(r.id())).cloned().collect())
    }
}

/// What picking decided: the title found, the candidates, the pokes tried, the takes kept
/// and turned down.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    pub title: Option<Title>,
    pub title_line: Option<String>,
    pub logo_cells: usize,
    pub candidates: usize,
    pub ranked: Vec<Value>,
    pub snap: Option<Candidate>,
    pub poked: Vec<Value>,
    pub takes: Vec<Take>,
    pub rejects: Vec<Take>,
    pub branch: Option<u64>,
    /// The screen Start led to answered the pad: (its last sample's frame, the answer).
    pub landing: Option<(u64, bool)>,
    pub play: Option<u64>,
}

/// The takes, given the title: gameplay candidates on every line with their facts and
/// reasons, ranked, then walked; and the titles in `found`.
#[allow(clippy::too_many_arguments)]
pub fn gameplay(
    lines: &Lines,
    fps: u32,
    title: Option<Title>,
    title_line: &str,
    after: &BTreeMap<String, u64>,
    oracle: &mut dyn Oracle,
    found: &[Found],
    screens: &[(String, String)],
    width: Option<usize>,
    pictures: bool,
) -> Result<Picked, Error> {
    let vector = oracle.vector();
    let samples = line_of(lines, title_line);
    let tsample = title.as_ref().map(|t| &samples[t.index]);
    let cells = title.as_ref().map_or(Vec::new(), |t| takes::logo_for(samples, t.index, fps, width, t.press, vector));
    let gameplay_lines: Vec<(&str, &[Sample])> =
        lines.iter().filter(|(n, _)| !TITLE_LINES.contains(&n.as_str())).map(|(n, s)| (n.as_str(), s.as_slice())).collect();
    let every = takes::judged_for(tsample, &cells, &gameplay_lines, fps, after, width, vector);
    let ranked: Vec<&Candidate> = every.iter().filter(|c| c.reasons.is_empty()).collect();
    let mut walk = Walk::new(lines, fps, screens, pictures);
    if lines.iter().any(|(n, _)| n == "menus") {
        walk.most = takes::TITLES_SHOWN;
    }
    walk.titles(oracle, found)?;
    oracle.phase("poke");
    oracle.widen();
    walk.snaps(oracle, &every)?;
    let (kept, rejects) = walk.result();
    let snap = kept
        .iter()
        .find(|t| t.kind == "snap")
        .and_then(|first| ranked.iter().find(|c| c.line == first.line && c.frame == first.frame).map(|c| (*c).clone()));
    Ok(Picked {
        title_line: title.as_ref().map(|_| title_line.to_string()),
        title,
        logo_cells: cells.len(),
        candidates: ranked.len(),
        ranked: ranked
            .iter()
            .take(8)
            .map(|c| json!({"line": c.line, "frame": c.frame, "score": float(c.score), "moving": c.moving, "parts": c.parts}))
            .collect(),
        snap,
        poked: walk.tried.clone(),
        takes: kept,
        rejects,
        ..Picked::default()
    })
}

/// Where titles may be, best first: a tape's loading screen (the `loading` line), the pick
/// (probe or presses), the screen Start led to (`landing`, when it didn't answer the pad), and
/// on an untouched boot the still fallback's pick. A line with presses gets no still fallback
/// beside its pick: before play it holds menus and tutorials (Thwaite's as a script picked its
/// tutorial panel). `left` are the other screens presses left before play (probe::screens_left),
/// looked at before the pick: a DOS game's title is most often the first picture a key left,
/// after its setup questions.
pub fn found_titles(
    lines: &Lines,
    fps: u32,
    title: Option<&Title>,
    title_line: &str,
    landing: Option<&str>,
    play: Option<usize>,
    left: &[Title],
) -> Vec<Found> {
    found_titles_for(lines, fps, title, title_line, landing, play, left, false)
}

#[allow(clippy::too_many_arguments)]
fn found_titles_for(
    lines: &Lines,
    fps: u32,
    title: Option<&Title>,
    title_line: &str,
    landing: Option<&str>,
    play: Option<usize>,
    left: &[Title],
    vector: bool,
) -> Vec<Found> {
    let mut out = Vec::new();
    let found =
        |line: &str, index: usize, how: &str, spare: bool| Found { line: line.into(), index, how: how.into(), spare, facts: Facts::new() };
    if lines.iter().any(|(n, s)| n == "loading" && !s.is_empty()) {
        out.push(found("loading", 0, "loading screen", false));
    }
    out.extend(left.iter().map(|f| found(title_line, f.index, &f.how, false)));
    if let Some(t) = title {
        out.push(found(title_line, t.index, &t.how, false));
    }
    if landing.is_some() {
        out.push(found("landing", line_of(lines, "landing").len() - 1, "after start", true));
    }
    if title_line == "boot" || title.is_none() {
        let samples = line_of(lines, title_line);
        let upto = play.unwrap_or(samples.len());
        if let Some(i) = takes::still_title_for(&samples[..upto], fps, 0, vector) {
            if !title.is_some_and(|t| t.index == i) {
                out.push(found(title_line, i, "still", title.is_some()));
            }
        }
    }
    out
}

/// The titles of a pad game whose menus were pressed through (System.menus): the probe's pick, and
/// every screen the boot or the `menus` line held, each with what takes::title_score ranks them
/// by: the seconds and the `times` the boot held it, its place on the `menus` line, and whether
/// Start `left` it.
fn menu_titles(lines: &Lines, fps: u32, title: Option<&Title>, on_boot: &[(usize, u64)], vector: bool) -> Vec<Found> {
    struct Screen {
        found: Found,
        held: u64,
        times: usize,
        menu: Option<usize>,
        start: bool,
    }
    let menus = line_of(lines, "menus");
    let mut screens: Vec<Screen> = Vec::new();
    let mut add = |line: &str, index: usize, how: &str, held: u64, menu: Option<usize>| {
        let sig = &line_of(lines, line)[index].sig;
        let same = |s: &&mut Screen| apart(sig, &line_of(lines, &s.found.line)[s.found.index].sig) < takes::VARIETY;
        if let Some(s) = screens.iter_mut().find(same) {
            s.held += held;
            s.times += (held > 0) as usize;
            s.menu = s.menu.or(menu);
            return;
        }
        let found = Found { line: line.into(), index, how: how.into(), spare: false, facts: Facts::new() };
        screens.push(Screen { found, held, times: (held > 0) as usize, menu, start: how == "probe" });
    };
    if let Some(t) = title {
        add("boot", t.index, &t.how, 0, None);
    }
    for &(i, held) in on_boot {
        add("boot", i, SHOWN, held, None);
    }
    for (n, (i, _)) in probe::shown_for(menus, fps, vector).into_iter().enumerate() {
        add("menus", i, SHOWN, 0, Some(n));
    }
    screens
        .into_iter()
        .map(|s| {
            let mut f = s.found;
            f.facts.insert("held".into(), float(s.held as f64 / fps as f64));
            f.facts.insert("times".into(), s.times.into());
            f.facts.insert("menu".into(), s.menu.map_or(Value::Null, Value::from));
            f.facts.insert("left".into(), s.start.into());
            f
        })
        .collect()
}

/// A pad game's takes: the Start probe, play from the title's state, the screen Start leads
/// to, then the walk over the candidates.
pub fn decide_pad(boot: Samples, states: &[u64], fps: u32, oracle: &mut dyn Oracle, screens: &[(String, String)]) -> Result<Picked, Error> {
    let vector = oracle.vector();
    let mut title = probe::pad_title_for(&boot, states, fps, vector, &mut |t| oracle.probe(t))?;
    let branch = title.as_ref().and_then(|t| t.state).unwrap_or(*states.last().expect("a boot has states"));
    let menus = oracle.menus(branch)?;
    let on_boot = if menus.is_some() { probe::shown_for(&boot, fps, vector) } else { Vec::new() };
    let before = title.clone();
    if let Some(t) = &mut title {
        t.index = probe::settled(&boot, &on_boot, t.index, fps);
        t.frame = boot[t.index].frame;
    }
    let played = oracle.play_from(branch)?;
    let mut lines: Lines = vec![("boot".into(), boot.clone()), ("played".into(), played)];
    let (mut landing, mut answers) = (None, None);
    if let Some(t) = title.as_ref().filter(|t| t.how == "probe") {
        let landed = oracle.land(t.state.expect("a probe's state"))?;
        let n = landed.len();
        lines.push(("landing".into(), landed));
        if n > 0 {
            let a = oracle.poke("landing", n - 1)?;
            answers = Some(a);
            landing = (!a).then_some("landing");
        }
    }
    let mut found = found_titles_for(&lines, fps, title.as_ref(), "boot", landing, None, &[], vector);
    if let Some(menus) = menus {
        lines.push(("menus".into(), menus));
        // The pick as it was before the screen settled, and where else a title may be, are kept
        // beside the screens held: as rejects, when one of those is a title.
        let others = found_titles_for(&lines, fps, before.as_ref(), "boot", landing, None, &[], vector);
        found = menu_titles(&lines, fps, title.as_ref(), &on_boot, vector);
        let picked = title.as_ref().map(|t| t.index);
        let others = others.into_iter().filter(|f| f.line != "boot" || Some(f.index) != picked).map(|f| Found { spare: true, ..f });
        // Where the pick stays first they are looked at straight after it, as with no menus.
        let after = if oracle.title_first() { usize::from(title.is_some()) } else { found.len() };
        found.splice(after..after, others);
    }
    let after = BTreeMap::from([
        ("boot".to_string(), title.as_ref().map_or(boot.last().map_or(0, |s| s.frame), |t| t.frame)),
        ("played".to_string(), branch + PRESS),
    ]);
    let width = oracle.sig_width();
    let mut result = gameplay(&lines, fps, title, "boot", &after, oracle, &found, screens, width, false)?;
    result.branch = Some(branch);
    if let Some(a) = answers {
        // the screen Start led to answers the pad: play, not a title
        result.landing = Some((line_of(&lines, "landing").last().expect("landed").frame, a));
    }
    super::search::searched(&mut result, lines, fps, branch, oracle, screens)?;
    Ok(result)
}

/// The takes on a line with its own presses (a walk or a script). `loading` is the loading
/// screen's line's one sample, when the tape showed one; `still` looks for play on still screens
/// too (System.waits); `width` is the signature's, so a frame drawn round the screen isn't taken
/// for the title's logo (takes::frame_lines); `left` looks at every screen a press left before
/// play as a title too (System.titles_left), and there a title that is the first play standing
/// still is dropped (`play_itself`); `pictures` says a poke that answered found what changed
/// wasn't words (Session::words on DOS), so a frame of play that answered isn't turned down as a
/// page of words (takes::judge's `plays`).
#[allow(clippy::too_many_arguments)]
pub fn decide_line(
    name: &str,
    samples: Samples,
    presses: &[Press],
    fps: u32,
    first: bool,
    oracle: &mut dyn Oracle,
    screens: &[(String, String)],
    loading: Option<Samples>,
    still: bool,
    width: Option<usize>,
    left: bool,
    pictures: bool,
    machine: &[u32],
) -> Result<Picked, Error> {
    oracle.phase("find play");
    // Port 1 of a C64 shares its wires with the keyboard, so a poke there types at the machine's
    // prompt, and that is no answer.
    // A crack intro answers too, as a press leaves it, and is no play either.
    let cracks = !machine.is_empty();
    let mut poke = |i: usize| {
        if probe::machines(&samples[i], machine) {
            return Ok(false);
        }
        Ok(oracle.poke(name, i)? && !(cracks && oracle.intro(name, samples[i].frame)?))
    };
    let mut play = probe::first_play(&samples, presses, fps, &mut poke, still)?;
    let mut title = match play {
        None if cracks => probe::title_unplayed(&samples, presses, fps, machine),
        _ => None,
    };
    if title.is_none() {
        title = probe::title_from_presses(&samples, presses, fps, play, &mut |p| oracle.effect(p), first)?;
    }
    let mut intros: Vec<Title> = Vec::new();
    // An intro passed over that moved on and came round again, long after its words came: the
    // same line of the crackers' text is on it.
    let came_back = |oracle: &mut dyn Oracle, intros: &[Title], frame: u64| -> Result<bool, Error> {
        let mut line = |f: u64| -> Result<Option<String>, Error> {
            Ok(oracle.look(name, f)?.get("cracked_shown").and_then(Value::as_str).filter(|t| !t.is_empty()).map(String::from))
        };
        let Some(shown) = intros.last().map(|_| line(frame)).transpose()?.flatten() else { return Ok(false) };
        for i in intros {
            if line(i.frame)?.as_ref() == Some(&shown) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    while let Some(t) = title.take_if(|_| cracks) {
        let next = probe::title_past(&samples, presses, fps, play, t.index, machine, width);
        let emptied = oracle.emptied(name, t.index);
        // A picture many dumps open on, on the list of known bad screens.
        let known = !screens.is_empty() && takes::known_screen(&oracle.look(name, t.frame)?, screens).is_some();
        let noise = match oracle.look(name, t.frame) {
            Ok(f) => takes::truthy(f.get("noise")) || takes::truthy(f.get("utility")) || takes::truthy(f.get("title_prompt")),
            Err(Error::Missing(_)) => false,
            Err(e) => return Err(e),
        };
        if emptied == Some(Emptied::Worded) || known || noise || oracle.intro(name, t.frame)? {
            intros.push(Title { how: if emptied.is_some() { EMPTIED.into() } else { t.how.clone() }, ..t });
        } else if came_back(oracle, &intros, t.frame)? {
            intros.push(Title { how: AGAIN.into(), ..t });
        } else if next.is_some() && emptied.is_some() {
            // A program of its own, passed over for the screen that followed.
            intros.push(Title { how: EMPTIED.into(), ..t });
        } else {
            title = Some(t);
            break;
        }
        title = next.filter(|_| intros.len() < INTROS);
    }
    if let (Some(p), None, false) = (play, &title, intros.is_empty()) {
        if let Some((t, press)) = probe::title_played(&samples, presses, fps, p) {
            let from = samples.partition_point(|s| s.frame <= press.frame);
            let later: Vec<Press> = presses.iter().filter(|p| **p >= press).cloned().collect();
            let mut poke = |i: usize| Ok(!probe::machines(&samples[from + i], machine) && oracle.poke(name, from + i)?);
            if let Some(q) = probe::first_play(&samples[from..], &later, fps, &mut poke, still)? {
                (title, play) = (Some(t), Some(from + q));
            }
        }
    }
    // Where there is no title, play comes after the last intro and mustn't look like it.
    let intro = intros.last().cloned();
    let past = intro.is_some();
    let after = match (play, title.as_ref().or(intro.as_ref())) {
        (Some(p), _) => samples[p].frame - 1,
        (None, Some(t)) => t.frame,
        _ => 0,
    };
    let mut lines: Lines = vec![(name.into(), samples.clone())];
    if let Some(l) = loading.filter(|l| !l.is_empty()) {
        lines.push(("loading".into(), l));
    }
    // Told as turned down, with the picture each was.
    let mut others: Vec<Title> = intros;
    if left {
        // The screen that held still before the first key, first: a DOS game's own title.
        let start = presses.iter().map(|p| p.frame).min();
        let before: Vec<Sample> = samples.iter().filter(|s| start.is_none_or(|st| s.frame < st)).cloned().collect();
        let i = takes::still_title(&before, fps, 0);
        if let Some(i) = i.filter(|&i| !title.as_ref().is_some_and(|t| t.index == i)) {
            others.push(Title { index: i, frame: samples[i].frame, state: None, press: None, how: "still before a key".into() });
        }
        let skip = title.as_ref().map(|t| t.index);
        let left_screens = probe::screens_left(&samples, presses, fps, play, &mut |p| oracle.effect(p), skip)?;
        others.extend(left_screens.into_iter().filter(|f| Some(f.index) != i));
    }
    let mut found = found_titles(&lines, fps, title.as_ref(), name, None, play, &others);
    if past {
        // The screens that held still were looked at (probe::title_past).
        found.retain(|f| f.how != "still");
    }
    if let (true, Some(play)) = (still, play) {
        // A game with no title page (Smiley, Senet, Zmiy) opens on its play: the screen the
        // title rules pick is play standing still, and every later frame of play was turned down
        // as looking like it. A title that looks like the first play (under takes::APART apart)
        // with no press between that left its screen (probe::LEFT) is play, not a title.
        let mut play_itself = |index: usize| -> Result<bool, Error> {
            if index >= play || differ(&samples[index].sig, &samples[play].sig) >= takes::APART {
                return Ok(false);
            }
            for p in presses.iter().filter(|p| samples[index].frame < p.frame && p.frame <= samples[play].frame) {
                if oracle.effect(p)?.is_some_and(|e| e >= LEFT) {
                    return Ok(false);
                }
            }
            // Where every screen left isn't looked at, only a screen the walk never got off, and no
            // page of words: a menu whose cursor answers the pad isn't play.
            let like = |s: &&Sample| differ(&s.sig, &samples[index].sig) < takes::APART;
            let rest = &samples[index..];
            Ok(left || 2 * rest.iter().filter(like).count() >= rest.len() && !is_text(&oracle.look(name, samples[index].frame)?, "title"))
        };
        let mut kept = Vec::new();
        for f in found {
            if f.line != name || !play_itself(f.index)? {
                kept.push(f);
            }
        }
        found = kept;
        if let Some(t) = &title {
            if play_itself(t.index)? {
                title = None;
            }
        }
    }
    let after = BTreeMap::from([(name.to_string(), after)]);
    let mut result = gameplay(&lines, fps, title.clone().or(intro.clone()), name, &after, oracle, &found, screens, width, pictures)?;
    let snaps = |r: &Picked| r.takes.iter().any(|t| t.kind == "snap");
    if title.is_some() && past && !snaps(&result) {
        // The screen past an intro may share its frame with play, or be play (Exolon's first
        // screen), and then all of play was turned down as looking like it.
        let mut again = gameplay(&lines, fps, intro, name, &after, oracle, &found, screens, width, pictures)?;
        let kept: Vec<String> = again.takes.iter().filter(|t| t.kind == "title").map(|t| t.id().to_string()).collect();
        again.takes.retain(|t| t.kind == "title" || !kept.iter().any(|k| k == t.id()));
        if snaps(&again) {
            result = Picked { title, title_line: result.title_line, logo_cells: result.logo_cells, ..again };
        }
    }
    result.play = play.map(|p| samples[p].frame);
    if name == "walk" {
        super::explore::explored(&mut result, lines, fps, name, oracle, screens, machine, width, pictures)?;
    }
    Ok(result)
}
