//! What a built core says about itself: the build record beside it (cores.py).

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::pixels::hex;

pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// `<core>_libretro.so` -> `<core>_libretro.json`.
pub fn record_path(so: &Path) -> PathBuf {
    let name = so.file_name().unwrap_or_default().to_string_lossy();
    so.with_file_name(format!("{}.json", name.strip_suffix(".so").unwrap_or(&name)))
}

/// The build record beside a core, when there is one and it is this very file.
pub fn record(so: &Path, digest: &str) -> Option<Value> {
    let rec: Value = serde_json::from_slice(&std::fs::read(record_path(so)).ok()?).ok()?;
    (rec.get("sha256")?.as_str()? == digest).then_some(rec)
}

/// The commit this core was built from, when its build record says so.
pub fn commit(so: &Path, digest: &str) -> Option<String> {
    record(so, digest)?.get("commit")?.as_str().map(String::from)
}

/// cores/cores.toml, as this binary was built with it.
pub const PINS: &str = include_str!("../../../cores/cores.toml");
const FIELDS: [&str; 9] = ["systems", "repo", "commit", "committed", "licence", "licence_file", "make", "output", "note"];

/// A core's pin: what cores.toml says of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub commit: String,
    pub table: toml::Table,
}

/// Core name -> its pin, from cores.toml's text. Err on a malformed table, so a typo can't
/// quietly build or record the wrong thing (cores.pins).
pub fn pins_from(text: &str) -> Result<std::collections::BTreeMap<String, Pin>, String> {
    let data: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut out = std::collections::BTreeMap::new();
    for (name, pin) in data {
        let toml::Value::Table(pin) = pin else { return Err(format!("{name}: not a table")) };
        let mut unknown: Vec<&str> = pin.keys().map(String::as_str).filter(|k| !FIELDS.contains(k)).collect();
        let mut missing: Vec<&str> = FIELDS.iter().copied().filter(|k| *k != "note" && !pin.contains_key(*k)).collect();
        if !unknown.is_empty() || !missing.is_empty() {
            unknown.sort();
            missing.sort();
            let list = |v: &[&str]| format!("[{}]", v.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(", "));
            return Err(format!("{name}: unknown {}, missing {}", list(&unknown), list(&missing)));
        }
        let commit = pin["commit"].as_str().unwrap_or("");
        if commit.len() != 40 || !commit.chars().all(|c| "0123456789abcdef".contains(c)) {
            return Err(format!("{name}: commit is 40 lower-case hex digits"));
        }
        if pin["output"].as_str() != Some(&format!("{name}_libretro.so")) {
            return Err(format!("{name}: output is {name}_libretro.so"));
        }
        let make_ok = pin["make"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(toml::Value::is_str));
        if !make_ok {
            return Err(format!("{name}: make is a list of strings"));
        }
        out.insert(name, Pin { commit: commit.to_string(), table: pin });
    }
    Ok(out)
}

/// The pinned cores: core name -> its pin.
pub fn pins() -> std::collections::BTreeMap<String, Pin> {
    pins_from(PINS).expect("cores.toml reads")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned() {
        let p = pins();
        assert_eq!(p["gambatte"].commit.len(), 40);
        assert!(p.contains_key("fceumm"));
        assert_eq!(
            pins_from("[x]\nsystems = []\n").unwrap_err(),
            "x: unknown [], missing ['commit', 'committed', 'licence', 'licence_file', 'make', 'output', 'repo']"
        );
    }
}
