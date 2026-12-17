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
