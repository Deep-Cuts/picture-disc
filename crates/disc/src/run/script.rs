//! A script: what one game's capture is told by hand.

use super::*;

/// The longest a script may run a game, in seconds.
const LONGEST: f64 = 1800.0;
/// The longest line DOS takes from a batch file, less room.
const LINE: usize = 120;

/// A game's CD made from its files (a script's `cd`): the `folder` of the dump that holds the
/// CD's files ("" for all of them) and the volume's `label`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cd {
    pub folder: String,
    pub label: String,
}

/// A script: core options to pin, buttons to hold from which frame, and for a DOS game
/// what to start and whether to plug in a joystick.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub options: BTreeMap<String, String>,
    pub inputs: Vec<(u64, String, u64)>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joystick: bool,
    /// What is in port 1 in place of a pad (System.plugs): a light gun, a mat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plug: Option<String>,
    /// DOS command lines run before the start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub first: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cd: Option<Cd>,
    /// How long to run, in place of the system's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// The frames that are the title and the gameplay pictures, chosen by eye, best first. None
    /// leaves that kind to the rules; an empty list says there is none to take.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snaps: Option<Vec<u64>>,
    /// Put those frames in front of what the rules pick on a pad game's own lines, in place of
    /// running the script alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
    /// A named control scheme in place of the system's own (systems::CONTROLS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<String>,
    /// An alternate core of the system's (System.alternates) this script was played on, run
    /// when no core is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
}

fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
}

const KEYS: [&str; 14] =
    ["options", "inputs", "note", "start", "joystick", "plug", "first", "cd", "seconds", "title", "snaps", "beside", "controls", "core"];
const ONLY: &str =
    "a script has only options, inputs, a start, a joystick, a plug and a note, and first, cd, seconds, title, snaps, beside, controls and core";

/// A script file: {"options": {key: value}, "inputs": [[frame, "a+b", hold], ...]}, and for a
/// DOS game "start", the program to start ("GAMES\KILO\KILO.BAT", any arguments after it, or
/// "D:\GAME.EXE" on its CD image; dos::start), and "joystick": true to plug in a joystick (the
/// second pad, "2:right", "2:b"; System.joystick). A DOS input may click and move the mouse
/// ("m:click", "m:x12"; retro::controls). "plug" names what an NES game has in port 1 in place
/// of a pad (System.plugs): "zapper", which "g:120,80" aims and "g:fire" shoots, or the Power
/// Pad's "mat-a" or "mat-b", whose buttons are keys.
///
/// "first" lists DOS commands to run from C:\ before the start, which may then be a program they
/// made (an archive that unpacks itself, an installer), and "cd" makes a CD of the dump's files
/// ({"folder": "CD", "label": "GAME"}, "" for all of them) and puts it in drive D (dos/iso.rs).
/// "seconds" is how long to run, and "title" and "snaps" are the frames to take as the title and
/// the gameplay, chosen by eye: frames from power-on, on a sample (every SAMPLE). "beside": true,
/// for a pad game, puts them in front of what the rules pick when they play it themselves.
///
/// `frame` is the first frame (from 1) the buttons are held on and `hold` how many frames they
/// stay down. An error on anything else, so a typo fails the capture instead of quietly
/// pressing nothing.
pub fn read_script(data: &Value) -> Result<Script, String> {
    let Value::Object(m) = data else { return Err(ONLY.into()) };
    if m.keys().any(|k| !KEYS.contains(&k.as_str())) {
        return Err(ONLY.into());
    }
    if m.get("start").is_some_and(|s| !s.is_string()) {
        return Err("a script's start is a program's path, as a string".into());
    }
    if m.get("joystick").is_some_and(|j| !j.is_boolean()) {
        return Err("a script's joystick is true or false".into());
    }
    if m.get("beside").is_some_and(|b| !b.is_boolean()) {
        return Err("a script's beside is true or false".into());
    }
    let plug = match m.get("plug") {
        None => None,
        Some(Value::String(p)) if !p.is_empty() => Some(p.clone()),
        Some(_) => return Err("a script's plug names what is in port 1".into()),
    };
    let controls = match m.get("controls") {
        None => None,
        Some(Value::String(c)) if crate::systems::CONTROLS.iter().any(|k| k.name == c) => Some(c.clone()),
        Some(v) => return Err(format!("a script's controls name a control scheme: {v}")),
    };
    let core = match m.get("core") {
        None => None,
        Some(Value::String(c)) if crate::systems::systems().iter().any(|s| s.alternates.contains(&c.as_str())) => Some(c.clone()),
        Some(v) => return Err(format!("a script's core names an alternate core: {v}")),
    };
    let beside = takes::truthy(m.get("beside"));
    if beside && !m.contains_key("title") && !m.contains_key("snaps") {
        return Err("a script beside the rules needs a title or snaps: the frames it adds".into());
    }
    let mut options = BTreeMap::new();
    match m.get("options") {
        None => {}
        Some(Value::Object(o)) => {
            for (k, v) in o {
                let Value::String(v) = v else { return Err("script options map names to values, both strings".into()) };
                options.insert(k.clone(), v.clone());
            }
        }
        Some(_) => return Err("script options map names to values, both strings".into()),
    }
    let mut inputs = Vec::new();
    let steps = match m.get("inputs") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(other) => return Err(format!("an input is [frame, buttons, hold], frame and hold 1 or more: {other}")),
    };
    for step in steps {
        let bad = || format!("an input is [frame, buttons, hold], frame and hold 1 or more: {step}");
        let Value::Array(s) = &step else { return Err(bad()) };
        if s.len() != 3 {
            return Err(bad());
        }
        let (Some(frame), Some(buttons), Some(hold)) = (s[0].as_i64(), s[1].as_str(), s[2].as_i64()) else { return Err(bad()) };
        if frame < 1 || hold < 1 {
            return Err(bad());
        }
        for b in buttons.split('+') {
            if b.starts_with("g:") && !matches!(plug.as_deref(), Some("zapper" | "superscope")) {
                return Err(format!("'{b}' is the light gun's: the script needs \"plug\": \"zapper\""));
            }
            if retro::control(b).is_none() {
                return Err(format!(
                    "no such button '{b}': a RetroPad button (b, start, ...), 2: and one for the second pad, or k: and a key (k:s, k:return)"
                ));
            }
        }
        inputs.push((frame as u64, buttons.to_string(), hold as u64));
    }
    let start = takes::truthy(m.get("start")).then(|| m["start"].as_str().unwrap_or("").to_string());
    let first = first_lines(m.get("first"))?;
    if !first.is_empty() && start.is_none() {
        return Err("a script's first lines need a start: what they lead to".into());
    }
    let cd = match m.get("cd") {
        None => None,
        Some(v) => Some(read_cd(v)?),
    };
    let seconds = match m.get("seconds") {
        None => None,
        Some(v) => Some(v.as_f64().filter(|s| *s > 0.0 && *s <= LONGEST).ok_or(format!("a script's seconds are up to {LONGEST}"))?),
    };
    Ok(Script {
        options,
        inputs,
        note: m.get("note").map_or(String::new(), py_str),
        start,
        joystick: takes::truthy(m.get("joystick")),
        plug,
        first,
        cd,
        seconds,
        title: frames(m.get("title"), "title")?,
        snaps: frames(m.get("snaps"), "snaps")?,
        beside,
        controls,
        core,
    })
}

fn first_lines(v: Option<&Value>) -> Result<Vec<String>, String> {
    let bad = || format!("a script's first is a list of DOS command lines, {LINE} characters at most");
    let Some(v) = v else { return Ok(Vec::new()) };
    let lines = v.as_array().ok_or_else(bad)?;
    let line = |l: &Value| {
        let s = l.as_str().filter(|s| !s.is_empty() && s.len() <= LINE && s.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
        s.map(String::from).ok_or_else(bad)
    };
    lines.iter().map(line).collect()
}

fn read_cd(v: &Value) -> Result<Cd, String> {
    let bad = || "a script's cd is {\"folder\": a folder of the dump or \"\", \"label\": the disc's name}".to_string();
    let o = v.as_object().ok_or_else(bad)?;
    if o.keys().any(|k| k != "folder" && k != "label") || o.values().any(|x| !x.is_string()) {
        return Err(bad());
    }
    let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_uppercase();
    let label = text("label");
    if label.len() > 32 || !label.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
        return Err(bad());
    }
    Ok(Cd { folder: text("folder").replace('\\', "/").trim_matches('/').to_string(), label })
}

fn frames(v: Option<&Value>, what: &str) -> Result<Option<Vec<u64>>, String> {
    let Some(v) = v else { return Ok(None) };
    let on = |f: &Value| f.as_u64().filter(|f| *f > 0 && f % SAMPLE == 0);
    let got = v.as_array().and_then(|a| a.iter().map(on).collect::<Option<Vec<u64>>>());
    got.map(Some).ok_or(format!("a script's {what} is a list of frames, each a multiple of {SAMPLE}"))
}

/// A script file, read and checked.
pub fn read_script_file(path: &Path) -> Result<Script, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("[Errno {}] {}: '{}'", e.raw_os_error().unwrap_or(0), library::strerror(&e), path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    read_script(&v)
}

impl Script {
    /// The options a script set, for its recipe: a formula keeps them beside the pins
    /// (formula::script_of).
    pub fn set_options(&self) -> Option<(String, Value)> {
        let keys: Vec<Value> = self.options.keys().cloned().map(Value::from).collect();
        (!keys.is_empty()).then(|| ("script_options".into(), keys.into()))
    }

    /// The script as the recipe and a report hold it: options, inputs, note, then the rest when
    /// it has them.
    pub fn to_value(&self) -> Value {
        let mut v = json!({"options": self.options, "inputs": self.inputs_value(), "note": self.note});
        if let Some(s) = &self.start {
            v["start"] = s.clone().into();
        }
        if self.joystick {
            v["joystick"] = true.into();
        }
        if let Some(p) = &self.plug {
            v["plug"] = p.clone().into();
        }
        if !self.first.is_empty() {
            v["first"] = self.first.clone().into();
        }
        if let Some(cd) = &self.cd {
            v["cd"] = json!({"folder": cd.folder, "label": cd.label});
        }
        if let Some(s) = self.seconds {
            v["seconds"] = float(s);
        }
        for (k, frames) in [("title", &self.title), ("snaps", &self.snaps)] {
            if let Some(f) = frames {
                v[k] = f.clone().into();
            }
        }
        if let Some(c) = &self.core {
            v["core"] = c.clone().into();
        }
        if self.beside {
            v["beside"] = true.into();
        }
        if let Some(c) = &self.controls {
            v["controls"] = c.clone().into();
        }
        v
    }

    /// The last frame named as a picture.
    pub fn last(&self) -> Option<u64> {
        self.title.iter().chain(&self.snaps).flatten().copied().max()
    }

    pub fn inputs_value(&self) -> Value {
        Value::Array(self.inputs.iter().map(|(f, b, h)| json!([f, b, h])).collect())
    }
}

/// Frame number -> the buttons held on it.
pub fn held(inputs: &[(u64, String, u64)]) -> BTreeMap<u64, BTreeSet<String>> {
    let mut down: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for (frame, buttons, hold) in inputs {
        for f in *frame..frame + hold {
            down.entry(f).or_default().extend(buttons.split('+').map(String::from));
        }
    }
    down
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_setup() {
        let v = json!({"options": {}, "inputs": [], "note": "", "start": "G\\GAME.EXE", "first": ["G\\GAME1.EXE -o"],
            "cd": {"folder": "CD", "label": "GAME"}, "seconds": 120.0, "title": [600], "snaps": []});
        let s = read_script(&v).unwrap();
        assert_eq!(s.cd, Some(Cd { folder: "CD".into(), label: "GAME".into() }));
        assert_eq!((s.seconds, s.title.clone(), s.snaps.clone()), (Some(120.0), Some(vec![600]), Some(vec![])));
        assert_eq!(s.to_value(), v);
        assert_eq!(read_script(&s.to_value()).unwrap(), s);
        for bad in [
            json!({"first": ["A.EXE"]}),
            json!({"start": "A.EXE", "first": ["A.EXE\r\nB"]}),
            json!({"cd": "CD"}),
            json!({"cd": {"folder": "", "name": "X"}}),
            json!({"seconds": 0}),
            json!({"seconds": 5000}),
            json!({"title": [601]}),
            json!({"beside": true}),
            json!({"beside": 1, "snaps": [600]}),
            json!({"snaps": 600}),
            json!({"plug": true}),
            json!({"inputs": [[60, "g:fire", 6]]}),
            json!({"plug": "zapper", "inputs": [[60, "g:9", 6]]}),
        ] {
            assert!(read_script(&bad).is_err(), "{bad}");
        }
        assert_eq!(read_script(&json!({})).unwrap().snaps, None);
        let v = json!({"options": {}, "inputs": [], "note": "", "snaps": [600], "beside": true});
        assert_eq!(read_script(&v).unwrap().to_value(), v);
        let v = json!({"options": {}, "inputs": [[60, "g:120,80+g:fire", 6]], "note": "", "plug": "zapper"});
        assert_eq!(read_script(&v).unwrap().to_value(), v);
    }
}
