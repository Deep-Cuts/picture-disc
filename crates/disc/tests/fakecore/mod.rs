//! The made-up libretro core of core.c, built with the C compiler Rust links with, so the
//! tests can run whole children with no real core.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Build it as `<core>_libretro.so` in this folder.
pub fn build(folder: &Path, core: &str) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let so = folder.join(format!("{core}_libretro.so"));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fakecore/core.c");
    let out = Command::new("cc").args(["-O1", "-shared", "-fPIC", "-o"]).arg(&so).arg(source).output().expect("a C compiler");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    so
}
