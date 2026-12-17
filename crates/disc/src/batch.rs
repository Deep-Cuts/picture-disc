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
