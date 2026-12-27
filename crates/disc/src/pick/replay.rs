//! What the pickers read and were told, kept as a test fixture (`--timeline`), and the same
//! decisions made again from one with no core (pick.rs).

use super::decide::line_of;
use super::*;

/// The decisions in a result, as plain data.
pub fn picked(result: &Picked) -> Value {
    json!({
        "title": result.title.as_ref().map_or(Value::Null, |t| json!({"line": result.title_line, "frame": t.frame, "how": t.how})),
        "snap": result.snap.as_ref().map_or(Value::Null, |c| json!({"line": c.line, "frame": c.frame})),
    })
}

/// The takes and rejects in a result as short rows: [kind, rank, line, frame, take] and
/// [kind, line, frame, reasons, take].
pub fn summary(result: &Picked) -> Value {
    json!({
        "takes": result.takes.iter().map(|t| json!([t.kind, t.rank, t.line, t.frame, t.id()])).collect::<Vec<_>>(),
        "rejects": result.rejects.iter().map(|t| json!([t.kind, t.line, t.frame, t.reasons, t.id()])).collect::<Vec<_>>(),
    })
}

/// What the pickers read and what the core told them (`--timeline`): a test fixture, which
/// `replay` decides again with no core.
#[allow(clippy::too_many_arguments)]
pub fn fixture<M: Machine>(
    session: &mut Session<M>,
    lines: &[Line],
    result: &Picked,
    policy: &str,
    inputs: &[Press],
    first: bool,
    width: Option<usize>,
) -> Value {
    let mut out = Map::new();
    out.insert("system".into(), session.system.id.into());
    out.insert("fps".into(), session.fps.into());
    out.insert("policy".into(), policy.into());
    out.insert("first".into(), first.into());
    if policy != "play" {
        out.insert("width".into(), width.map_or(Value::Null, Value::from));
        let machine = session.machine_numbers();
        if !machine.is_empty() {
            out.insert("machine".into(), machine.into());
        }
    }
    out.insert("inputs".into(), inputs.iter().map(Press::to_value).collect());
    let mut ls = Map::new();
    for l in lines {
        ls.insert(
            l.name.clone(),
            json!({"start": l.start, "states": l.states.keys().collect::<Vec<_>>(), "samples": takes::pack(&l.samples, false)}),
        );
    }
    out.insert("lines".into(), Value::Object(ls));
    let probes: Vec<Sample> = session
        .record
        .probes
        .iter()
        .map(|(&t, sig)| Sample { frame: t, bg: 0.0, detail: 0.0, colours: 0, diff: 0.0, sig: sig.clone() })
        .collect();
    out.insert("probes".into(), takes::pack(&probes, true));
    out.insert("pokes".into(), Value::Object(session.record.pokes.clone()));
    out.insert("effects".into(), Value::Object(session.record.effects.clone()));
    out.insert("looks".into(), Value::Object(session.record.looks.clone()));
    if session.system.search || session.system.explore {
        out.insert("moved".into(), Value::Object(session.record.moved.clone()));
        out.insert("found".into(), Value::Object(session.record.found.clone()));
    }
    out.insert("picked".into(), picked(result));
    out.insert("takes".into(), summary(result));
    Value::Object(out)
}

/// The oracle `replay` asks: every answer read back from a fixture.
struct Replay<'a> {
    data: &'a Value,
    lines: &'a Lines,
    probes: BTreeMap<u64, Vec<u32>>,
    main: String,
    /// Screens the search found so far.
    searched: usize,
}

impl Replay<'_> {
    fn said(&self, kind: &str, line: &str, frame: u64) -> Result<&Value, Error> {
        self.data[kind].get(line).and_then(|m| m.get(frame.to_string())).ok_or_else(|| missing(format!("{kind} {line} {frame}")))
    }

    fn start(&self, line: &str) -> Option<u64> {
        self.data["lines"].get(line).and_then(|l| l["start"].as_u64())
    }
}

impl Oracle for Replay<'_> {
    fn probe(&mut self, t: u64) -> Result<Vec<u32>, Error> {
        self.probes.get(&t).cloned().ok_or_else(|| missing(t))
    }

    fn play_from(&mut self, branch: u64) -> Result<Samples, Error> {
        let start = self.start("played").ok_or_else(|| missing("played"))?;
        if branch != start {
            return Err(missing(format!("played from {start} then, {branch} now")));
        }
        Ok(line_of(self.lines, "played").clone())
    }

    fn land(&mut self, t: u64) -> Result<Samples, Error> {
        let start = self.start("landing").ok_or_else(|| missing("landing"))?;
        if start != t {
            return Err(missing(format!("landed from {start} then, {t} now")));
        }
        Ok(line_of(self.lines, "landing").clone())
    }

    fn menus(&mut self, t: u64) -> Result<Option<Samples>, Error> {
        match self.start("menus") {
            None => Ok(None),
            Some(start) if start == t => Ok(Some(line_of(self.lines, "menus").clone())),
            Some(start) => Err(missing(format!("menus from {start} then, {t} now"))),
        }
    }

    fn title_first(&self) -> bool {
        self.data["system"].as_str().and_then(crate::systems::get).is_some_and(|s| s.title_first)
    }

    fn vector(&self) -> bool {
        self.data["system"].as_str().and_then(crate::systems::get).is_some_and(|s| s.vector)
    }

    fn sig_width(&self) -> Option<usize> {
        self.data.get("width").and_then(Value::as_u64).map(|w| w as usize)
    }

    fn poke(&mut self, line: &str, index: usize) -> Result<bool, Error> {
        let frame = self.lines.iter().find(|(n, _)| n == line).ok_or_else(|| missing(line))?.1[index].frame;
        self.said("pokes", line, frame)?.as_bool().ok_or_else(|| Error::Other(format!("poke {line} {frame} isn't true or false")))
    }

    fn answer(&mut self, line: &str, frame: u64) -> Result<Option<Value>, Error> {
        if self.data.get("moved").is_none() {
            return Ok(None); // recorded on a system that isn't searched
        }
        self.said("moved", line, frame).cloned().map(Some)
    }

    fn search(&mut self, _t: u64, reach: bool) -> Result<Option<(String, Samples, u64, f64)>, Error> {
        let name = format!("{SEARCHED}{}", self.searched + 1);
        let Some(found) = self.data.get("found").and_then(|f| f.get(&name)).filter(|f| f[2] == reach) else { return Ok(None) };
        self.searched += 1;
        let (Some(from), Some(share)) = (found[0].as_u64(), found[1].as_f64()) else { return Err(missing(name)) };
        Ok(Some((name.clone(), line_of(self.lines, &name).clone(), from, share)))
    }

    fn explores(&self) -> bool {
        self.data.get("moved").is_some()
    }

    fn explore(&mut self, reach: bool, _title: u64) -> Result<Option<Searched>, Error> {
        let typed = self.data["found"][format!("{SEARCHED}{}", self.searched + 1)][3] == true;
        Ok(self.search(0, reach)?.map(|(name, samples, from, share)| (name, samples, from, share, typed)))
    }

    fn effect(&mut self, press: &Press) -> Result<Option<f64>, Error> {
        let main = self.main.clone();
        Ok(self.said("effects", &main, press.frame)?.as_f64())
    }

    fn look(&mut self, line: &str, frame: u64) -> Result<Facts, Error> {
        self.said("looks", line, frame)?.as_object().cloned().ok_or_else(|| Error::Other(format!("look {line} {frame} isn't facts")))
    }

    /// A frame never looked at is no intro: the fixtures recorded before it was asked.
    fn intro(&mut self, line: &str, frame: u64) -> Result<bool, Error> {
        match self.look(line, frame) {
            Err(Error::Missing(_)) => Ok(false),
            facts => Ok(takes::crack_intro(&facts?)),
        }
    }
}

/// Decide again from a fixture: the same code as a capture, the core's answers read back
/// from what it said then. An answer the fixture lacks is Error::Missing: the decisions
/// asked the core something new.
pub fn replay(data: &Value, screens: &[(String, String)]) -> Result<Picked, Error> {
    let fps = data["fps"].as_u64().ok_or_else(|| missing("fps"))? as u32;
    let mut lines: Lines = Vec::new();
    for (n, l) in data["lines"].as_object().ok_or_else(|| missing("lines"))? {
        lines.push((n.clone(), Rc::new(takes::unpack(&l["samples"]).map_err(Error::Other)?)));
    }
    let probes = takes::unpack(&data["probes"]).map_err(Error::Other)?.into_iter().map(|s| (s.frame, s.sig)).collect();
    if data["policy"] == "play" {
        let states: Vec<u64> =
            data["lines"]["boot"]["states"].as_array().ok_or_else(|| missing("boot states"))?.iter().filter_map(Value::as_u64).collect();
        let boot = line_of(&lines, "boot").clone();
        let mut oracle = Replay { data, lines: &lines, probes, main: "boot".into(), searched: 0 };
        return decide_pad(boot, &states, fps, &mut oracle, screens);
    }
    let system = data["system"].as_str().and_then(crate::systems::get).ok_or_else(|| missing("system"))?;
    let name = lines.iter().map(|(n, _)| n.clone()).find(|n| !TITLE_LINES.contains(&n.as_str())).ok_or_else(|| missing("a line"))?;
    let presses: Vec<Press> = data["inputs"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(Press::of_value).collect());
    let samples = line_of(&lines, &name).clone();
    let loading = lines.iter().find(|(n, _)| n == "loading").map(|(_, s)| s.clone());
    let width = data.get("width").and_then(Value::as_u64).map(|w| w as usize);
    let first = data["first"].as_bool().unwrap_or(true);
    let machine: Vec<u32> = data["machine"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|v| Some(v.as_u64()? as u32)).collect());
    let mut oracle = Replay { data, lines: &lines, probes, main: name.clone(), searched: 0 };
    decide_line(
        &name,
        samples,
        &presses,
        fps,
        first,
        &mut oracle,
        screens,
        loading,
        system.waits,
        width,
        system.titles_left,
        system.font == "dos",
        &machine,
    )
}
