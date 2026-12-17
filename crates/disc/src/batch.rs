//! The work folder's reports (batch.py's `report_path` and `save_report`). Batches
//! themselves come with task 0609ed14.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::json::dumps;

pub fn report_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("takes").join(system).join(&sha1[..2.min(sha1.len())]).join(format!("{sha1}.json"))
}

/// Write a dump's report into the work folder whole or not at all, so a kill can't leave
/// half a report that reads as a capture.
pub fn save_report(work: &Path, report: &Value) -> std::io::Result<PathBuf> {
    let system = report["system"].as_str().unwrap_or("?");
    let sha1 = report["sha1"].as_str().unwrap_or("?");
    let dest = report_path(work, system, sha1);
    std::fs::create_dir_all(dest.parent().expect("a folder"))?;
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, dumps(report, Some(1)) + "\n")?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

/// A hand-written script a batch captures that dump with.
pub fn script_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("scripts").join(system).join(format!("{sha1}.json"))
}

/// A dump's report in the work folder, when it is there and reads.
pub fn read_report(work: &Path, system: &str, sha1: &str) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(report_path(work, system, sha1)).ok()?).ok()
}

// -- runs.tsv -----------------------------------------------------------------------------

pub const RUNS: &str = "runs.tsv";
pub const RUNS_HEADER: &str =
    "# Picture Disc runs, format 1: at, system, sha1, result, tries, cpu, wall, peak_mb, read, wrote, takes, rejects, recipe\n";

/// runs.tsv's columns, from its header.
pub fn fields() -> Vec<&'static str> {
    RUNS_HEADER.split_once(": ").expect("a header").1.trim().split(", ").collect()
}

/// A value as Python's str() gives it.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) if n.is_f64() => crate::json::float_repr(n.as_f64().unwrap_or(f64::NAN)),
        Value::Number(n) => n.to_string(),
        other => crate::json::dumps(other, None),
    }
}

/// A runs.tsv row for an attempt (batch.runs_row): its cells in the header's order. `at`
/// is the time it is written, as `%Y-%m-%dT%H:%M:%S` in UTC.
pub fn runs_row(report: &Value, tries: u64, dump_bytes: u64, wrote: u64, at: &str) -> Vec<(&'static str, String)> {
    let ok = report.get("ok").is_some_and(|v| v.as_bool().unwrap_or(false));
    let get = |k: &str| report.get(k).map_or(String::new(), py_str);
    let count = |k: &str| if ok { report.get(k).and_then(Value::as_array).map_or(0, Vec::len).to_string() } else { String::new() };
    vec![
        ("at", at.to_string()),
        ("system", get("system")),
        ("sha1", get("sha1")),
        ("result", if ok { "ok".into() } else { report.get("error").map_or("failed".into(), py_str) }),
        ("tries", tries.to_string()),
        ("cpu", report.get("cpu").and_then(|c| c.get("total")).map_or(String::new(), py_str)),
        ("wall", get("wall")),
        ("peak_mb", get("peak_mb")),
        ("read", dump_bytes.to_string()),
        ("wrote", wrote.to_string()),
        ("takes", count("takes")),
        ("rejects", count("rejects")),
        ("recipe", get("recipe_id")),
    ]
}

/// Append a row to runs.tsv, writing its header first when the file is new.
pub fn append_run(work: &Path, row: &[(&str, String)]) -> std::io::Result<()> {
    use std::io::Write;
    let path = work.join(RUNS);
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    let mut text = if new { RUNS_HEADER.to_string() } else { String::new() };
    let fields = fields();
    let cells: Vec<String> =
        fields.iter().map(|k| row.iter().find(|(n, _)| n == k).map_or(String::new(), |(_, v)| v.replace('\t', " "))).collect();
    text.push_str(&cells.join("\t"));
    text.push('\n');
    f.write_all(text.as_bytes())
}

/// runs.tsv's rows, each its column names to their cells; a line of another width is left out.
pub fn read_runs(work: &Path) -> Vec<Vec<(&'static str, String)>> {
    let Ok(text) = std::fs::read_to_string(work.join(RUNS)) else { return Vec::new() };
    let fields = fields();
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|parts| parts.len() == fields.len())
        .map(|parts| fields.iter().copied().zip(parts.into_iter().map(String::from)).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn runs_rows() {
        let dir = std::env::temp_dir().join(format!("pd-runs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = json!({"ok": true, "system": "nes", "sha1": "ab", "cpu": {"total": 1.5}, "wall": 2.25, "peak_mb": 80,
                        "takes": [1, 2], "rejects": [], "recipe_id": "abc"});
        let bad = json!({"ok": false, "system": "nes", "sha1": "cd", "error": "cpu\tlimit", "wall": 3.0});
        append_run(&dir, &runs_row(&ok, 1, 100, 200, "2026-12-17T00:00:00")).unwrap();
        append_run(&dir, &runs_row(&bad, 2, 100, 0, "2026-12-17T00:00:01")).unwrap();
        let text = std::fs::read_to_string(dir.join(RUNS)).unwrap();
        assert_eq!(
            text,
            format!(
                "{RUNS_HEADER}2026-12-17T00:00:00\tnes\tab\tok\t1\t1.5\t2.25\t80\t100\t200\t2\t0\tabc\n\
                 2026-12-17T00:00:01\tnes\tcd\tcpu limit\t2\t\t3.0\t\t100\t0\t\t\t\n"
            )
        );
        let rows = read_runs(&dir);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][3], ("result", "cpu limit".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
