//! The runner on the homebrew test ROMs in tests/roms, through real cores (test_capture.py).
//!
//! Skipped when the cores aren't there: name a folder of <core>_libretro.so files with
//! PICTURE_DISC_CORES, or keep them in <work folder>/cores.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn roms() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms")
}

fn cores() -> PathBuf {
    disc::cli::cores_folder(None, &disc::cli::work_folder(None))
}

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Capture a test ROM with the binary into a fresh work folder; None when its core isn't there.
fn capture(rom: &str, core: &str, args: &[&str]) -> Option<(Work, Value)> {
    let cores = cores();
    if !cores.join(format!("{core}_libretro.so")).is_file() {
        eprintln!("skipped: no {core}_libretro.so in {}", cores.display());
        return None;
    }
    let work = Work(std::env::temp_dir().join(format!("pd-capture-test-{}-{}", std::process::id(), core)));
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc-rs"))
        .arg("capture")
        .arg("--work")
        .arg(&work.0)
        .arg("--cores")
        .arg(&cores)
        .args(args)
        .arg(roms().join(rom))
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let takes = work.0.join("takes");
    let report = walk(&takes).into_iter().find(|p| p.extension().is_some_and(|e| e == "json")).expect("a report");
    let r: Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    Some((work, r))
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn ucity_frames_are_pythons() {
    // `capture --at 600 --at 1200` of µCity under the Python runner (and the spike, 2026-12-17).
    let Some((work, r)) = capture("ucity/ucity.gbc", "gambatte", &["--at", "600", "--at", "1200", "--seconds", "25"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["system"], "gbc");
    let takes: Vec<&str> = r["frames"].as_array().unwrap().iter().map(|f| f["take"].as_str().unwrap()).collect();
    assert_eq!(takes, ["ad74be654350d971", "60bfd5334c0a47ce"]);
    assert_eq!(r["state"]["repeats"], true);
    assert_eq!(r["recipe"]["policy"], "boot");
    assert!(r["host"].as_str().unwrap().starts_with("rust "));
    let png = std::fs::read(work.0.join("frames/gbc").join(r["sha1"].as_str().unwrap()).join("ad74be654350d971.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let credit = disc::pixels::credit("gbc", r["sha1"].as_str().unwrap());
    assert!(png.windows(credit.len()).any(|w| w == credit.as_bytes()));
}

#[test]
fn a_script_presses_and_pins() {
    let script = std::env::temp_dir().join(format!("pd-script-test-{}.json", std::process::id()));
    std::fs::write(&script, r#"{"note": "Start at 2 s", "inputs": [[120, "start", 5]], "options": {"fceumm_palette": "default"}}"#)
        .unwrap();
    let got = capture("thwaite/thwaite.nes", "fceumm", &["--at", "300", "--seconds", "10", "--script", script.to_str().unwrap()]);
    let _ = std::fs::remove_file(&script);
    let Some((_work, r)) = got else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["policy"], "script");
    assert_eq!(r["recipe"]["inputs"], serde_json::json!([[120, "start", 5]]));
    assert_eq!(r["state"]["repeats"], true);
    assert!(r["core"]["pins_missed"].as_array().unwrap().is_empty());
}
