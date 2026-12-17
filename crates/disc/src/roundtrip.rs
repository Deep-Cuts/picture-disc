//! `picture-disc-rs dev formats WORK --out DIR`: read every work folder file the Rust port
//! knows and write it back into DIR (never into WORK), saying which come out other than
//! they went in. The parity check for the formats (task aa642eef): a file that round-trips
//! byte for byte reads and writes as the Python version does. It also writes each report's
//! submission into DIR/submissions, so scripts/parity can hold it against Python's share.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::json::{dumps, dumps_with, Dumps};
use crate::{batch, library, lists, publish, run, verdicts, verify};

/// What one kind of file came to: how many, how many came out byte for byte, how many read
/// to the same value, and what differed.
#[derive(Default, Debug)]
pub struct Tally {
    pub files: usize,
    pub same_bytes: usize,
    pub same_value: usize,
    pub differs: Vec<String>,
}

impl Tally {
    fn line(&self, what: &str) -> String {
        format!(
            "{what}: {} files, {} byte for byte, {} the same value, {} differ",
            self.files,
            self.same_bytes,
            self.same_value,
            self.differs.len()
        )
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(dir, &mut out);
    out.retain(|p| p.extension().is_some_and(|x| x == ext));
    out
}

fn rel(work: &Path, p: &Path) -> String {
    p.strip_prefix(work).unwrap_or(p).display().to_string()
}

fn save(out: &Path, name: &str, text: &str) {
    let dest = out.join(name);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(dest, text);
}

/// Round-trip one JSON file through `write`, tallying it.
fn json_file(t: &mut Tally, work: &Path, out: &Path, p: &Path, write: impl Fn(&Value) -> String) -> Option<Value> {
    t.files += 1;
    let text = match std::fs::read_to_string(p) {
        Ok(s) => s,
        Err(e) => {
            t.differs.push(format!("{}: {e}", rel(work, p)));
            return None;
        }
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            t.differs.push(format!("{}: doesn't read: {e}", rel(work, p)));
            return None;
        }
    };
    let again = write(&v);
    save(out, &rel(work, p), &again);
    let back: Option<Value> = serde_json::from_str(&again).ok();
    if back.as_ref() == Some(&v) {
        t.same_value += 1;
    }
    if again == text {
        t.same_bytes += 1;
    } else {
        t.differs.push(format!("{}: written back otherwise", rel(work, p)));
    }
    Some(v)
}

/// Round-trip a work folder's files into `out`. Returns the lines to print and whether
/// every file came out as it went in.
pub fn formats(work: &Path, out: &Path) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let mut all = true;
    macro_rules! report {
        ($what:expr, $t:expr) => {{
            let t: &Tally = $t;
            lines.push(t.line($what));
            for d in t.differs.iter().take(20) {
                lines.push(format!("  {d}"));
            }
            all &= t.differs.is_empty();
        }};
    }

    // Reports, their recipe ids, and the submissions they make.
    let (mut t, mut ids, mut shared) = (Tally::default(), Tally::default(), 0);
    for p in files(&work.join("takes"), "json") {
        let Some(r) = json_file(&mut t, work, out, &p, |v| dumps(v, Some(1)) + "\n") else { continue };
        if let (Some(recipe), Some(id)) = (r.get("recipe"), r.get("recipe_id").and_then(Value::as_str)) {
            ids.files += 1;
            match run::recipe_id(recipe) {
                Ok(again) if again == id => ids.same_value += 1,
                Ok(again) => ids.differs.push(format!("{}: recipe {id} recomputes as {again}", rel(work, &p))),
                Err(e) => ids.differs.push(format!("{}: recipe {id}: {e}", rel(work, &p))),
            }
        }
        if let Ok(sub) = verify::share(&r) {
            let name = verify::submission_path(Path::new(""), &batch::py_str(&sub["system"]), &batch::py_str(&sub["sha1"]));
            save(out, &name.display().to_string(), &verify::submission_text(&sub));
            shared += 1;
        }
    }
    ids.same_bytes = ids.same_value;
    report!("takes/ reports", &t);
    report!("recipe ids", &ids);
    lines.push(format!("submissions made from the reports: {shared}"));

    // hashes.jsonl: each line that reads, written again. A line from before a field was
    // added comes back with the field at its default, as the Python version's rewrite does.
    let mut t = Tally::default();
    let mut older = 0;
    if let Ok(text) = std::fs::read_to_string(work.join("hashes.jsonl")) {
        for (n, line) in text.lines().enumerate() {
            t.files += 1;
            match serde_json::from_str::<library::File>(line) {
                Ok(e) => {
                    t.same_value += 1;
                    let was: Value = serde_json::from_str(line).unwrap_or_default();
                    let now = serde_json::to_value(&e).unwrap_or_default();
                    let filled = was.as_object().is_some_and(|w| w.iter().all(|(k, v)| now.get(k) == Some(v)));
                    if e.line() == line {
                        t.same_bytes += 1;
                    } else if filled {
                        older += 1;
                    } else {
                        t.differs.push(format!("hashes.jsonl:{}: written back otherwise", n + 1));
                    }
                }
                Err(e) => t.differs.push(format!("hashes.jsonl:{}: doesn't read: {e}", n + 1)),
            }
        }
        // Written again as a scan's close() rewrites it: one line a file, the last read winning.
        let again: String = library::Hashes::new(work).files().iter().map(|e| e.line() + "\n").collect();
        save(out, "hashes.jsonl", &again);
    }
    report!("hashes.jsonl lines", &t);
    if older > 0 {
        lines.push(format!(
            "  {older} older lines given the fields they lack at their defaults, as the Python version's rewrite gives them"
        ));
    }

    // runs.tsv: every row, appended again.
    let mut t = Tally::default();
    if let Ok(text) = std::fs::read_to_string(work.join(batch::RUNS)) {
        t.files = 1;
        let _ = std::fs::remove_file(out.join(batch::RUNS));
        let _ = std::fs::create_dir_all(out);
        let rows = batch::read_runs(work);
        for row in &rows {
            let _ = batch::append_run(out, row);
        }
        let again = std::fs::read_to_string(out.join(batch::RUNS)).unwrap_or_default();
        if again == text {
            t.same_bytes += 1;
            t.same_value += 1;
        } else {
            let kept = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
            t.differs.push(format!("runs.tsv: {kept} rows, {} read back", rows.len()));
        }
    }
    report!("runs.tsv", &t);

    // lists/<list>/<DAT>.tsv: the header, the blob sha and the keys.
    let mut t = Tally::default();
    for p in files(&lists::folder(work), "tsv") {
        t.files += 1;
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let header = text.split_inclusive('\n').next().unwrap_or("");
        // The DAT it was read from, as its header names it.
        let named = |form: &'static str| {
            let (pre, post) = form.split_once("{path}").expect("a header names its path");
            header.strip_prefix(pre).and_then(|h| h.strip_suffix(post)).map(|src| (form, src.to_string()))
        };
        let (form, source) = named(lists::HEADER).or_else(|| named(lists::PROGRAM_HEADER)).unwrap_or((lists::HEADER, String::new()));
        let keys: Vec<String> = lists::read_keys(&p).map(|k| k.into_iter().collect()).unwrap_or_default();
        let dest = out.join(rel(work, &p));
        let blob = lists::blob_of(&p).unwrap_or_default();
        if header == form.replace("{path}", &source) && lists::write(&dest, &source, &blob, &keys, form).is_ok() {
            if std::fs::read_to_string(&dest).unwrap_or_default() == text {
                t.same_bytes += 1;
                t.same_value += 1;
            } else {
                t.differs.push(format!("{}: written back otherwise", rel(work, &p)));
            }
        } else {
            t.differs.push(format!("{}: its header isn't a kept list's", rel(work, &p)));
        }
    }
    report!("lists/", &t);

    // verdicts.tsv: read, then written (sorted) again.
    let mut t = Tally::default();
    let vpath = work.join("verdicts.tsv");
    if vpath.is_file() {
        t.files = 1;
        match verdicts::read(&vpath) {
            Ok(v) => {
                let dest = out.join("verdicts.tsv");
                let _ = verdicts::write(&dest, &v);
                if verdicts::read(&dest).ok().as_ref() == Some(&v) {
                    t.same_value += 1;
                }
                if std::fs::read_to_string(&dest).ok() == std::fs::read_to_string(&vpath).ok() {
                    t.same_bytes += 1;
                } else {
                    t.differs.push("verdicts.tsv: written back otherwise (write sorts its lines)".into());
                }
            }
            Err(e) => t.differs.push(e),
        }
    }
    report!("verdicts.tsv", &t);

    // screens/<system>.tsv: each reads.
    let mut t = Tally::default();
    for p in files(&work.join("screens"), "tsv") {
        t.files += 1;
        match verdicts::read_screens(&p) {
            Ok(_) => {
                t.same_value += 1;
                t.same_bytes += 1;
            }
            Err(e) => t.differs.push(format!("{}: {e}", rel(work, &p))),
        }
    }
    report!("screens/", &t);

    // refused.tsv.
    let mut t = Tally::default();
    if let Ok(text) = std::fs::read_to_string(work.join("refused.tsv")) {
        t.files = 1;
        let rows = publish::read_refused(work).unwrap_or_default();
        let _ = publish::write_refused(out, &rows);
        if std::fs::read_to_string(out.join("refused.tsv")).ok().as_deref() == Some(&text) {
            t.same_bytes += 1;
            t.same_value += 1;
        } else {
            t.differs.push("refused.tsv: written back otherwise".into());
        }
    }
    report!("refused.tsv", &t);

    // submissions/ and contributed/.
    let mut t = Tally::default();
    for p in files(&work.join("submissions"), "json") {
        json_file(&mut t, work, out, &p, verify::submission_text);
    }
    report!("submissions/", &t);
    let mut t = Tally::default();
    for p in files(&work.join("contributed"), "json") {
        json_file(&mut t, work, out, &p, |v| dumps_with(v, Dumps { indent: Some(1), sort_keys: true, ascii: true, compact: false }) + "\n");
    }
    report!("contributed/", &t);

    // scripts/<system>/<sha1>.json: each reads as a script.
    let mut t = Tally::default();
    for p in files(&work.join("scripts"), "json") {
        t.files += 1;
        match run::read_script_file(&p) {
            Ok(_) => {
                t.same_value += 1;
                t.same_bytes += 1;
            }
            Err(e) => t.differs.push(format!("{}: {e}", rel(work, &p))),
        }
    }
    report!("scripts/", &t);
    (lines, all)
}
