//! The pinned cores (cores/cores.toml), what a built core says about itself (cores.py),
//! and building them at their pins (scripts/build-cores, now `cores build` and `cores
//! check`).
//!
//! Each core is fetched at its commit alone (no history), patched with
//! `cores/patches/<core>/*.patch` in name order (`git apply`), built with the repo's own
//! makefile, and left in the cores folder as `<core>_libretro.so` with its licence
//! (`.LICENSE`) and its build record (`.json`: repo, commit, licence, the .so's sha256,
//! compiler, and each patch's name and sha256 when it has any). With dosbox_pure it also
//! fetches CWSDPMI, checked against its pinned hashes, with its terms (`CWSDPMI.DOC`).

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

/// The pinned cores in cores.toml's order.
pub fn pin_order() -> Vec<(String, Pin)> {
    let order: toml::Table = PINS.parse().expect("cores.toml reads");
    let mut pins = pins();
    order.keys().filter_map(|k| pins.remove(k).map(|p| (k.clone(), p))).collect()
}

/// The cores a system runs today, in the pins file's order.
pub fn used() -> Vec<String> {
    let wanted: std::collections::BTreeSet<&str> = crate::systems::systems().iter().map(|s| s.core).collect();
    pin_order().into_iter().map(|(n, _)| n).filter(|n| wanted.contains(n.as_str())).collect()
}

/// Where the patches are: `cores/patches/` of the repository this binary was built from.
pub const PATCHES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cores/patches");

/// A core's patches, in name order: `<patches>/<core>/*.patch`.
pub fn patches(root: &Path, core: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(root.join(core))
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "patch") && p.is_file()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// Why a build stopped, said as `error: ...`.
pub type Failed = String;

fn git(args: &[&str], cwd: &Path) -> Result<String, Failed> {
    let out = std::process::Command::new("git").args(args).current_dir(cwd).output().map_err(|e| format!("error: git: {e}"))?;
    if !out.status.success() {
        return Err(format!("error: git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The first line `<name> --version` prints, None when it can't run or says nothing.
fn compiler(name: &str) -> Option<String> {
    let out = std::process::Command::new(name).arg("--version").output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next().map(String::from)
}

/// platform.libc_ver() joined: "glibc 2.44".
fn libc_version() -> Option<String> {
    let out = std::process::Command::new("getconf").arg("GNU_LIBC_VERSION").output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Build one core at its pin into `out`, in `build_root/<name>`; returns its build record.
pub fn build(name: &str, pin: &Pin, build_root: &Path, out: &Path, jobs: usize, patch_root: &Path) -> Result<Value, Failed> {
    let t = &pin.table;
    let text = |k: &str| t.get(k).and_then(toml::Value::as_str).unwrap_or("").to_string();
    let make: Vec<String> = t["make"].as_array().expect("checked").iter().filter_map(|a| a.as_str().map(String::from)).collect();
    let src = build_root.join(name);
    let _ = std::fs::remove_dir_all(&src);
    std::fs::create_dir_all(&src).map_err(|e| format!("error: {name}: {e}"))?;
    git(&["init", "-q"], &src)?;
    println!("{name}: fetching {} from {}", &pin.commit[..12], text("repo"));
    git(&["fetch", "-q", "--depth", "1", &text("repo"), &pin.commit], &src)?;
    git(&["checkout", "-q", "--detach", "FETCH_HEAD"], &src)?;
    let head = git(&["rev-parse", "HEAD"], &src)?;
    if head != pin.commit {
        return Err(format!("error: {name}: fetched {head}, not the pinned {}", pin.commit));
    }
    let mut applied = Vec::new();
    for p in patches(patch_root, name) {
        let file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let abs = std::path::absolute(&p).unwrap_or(p.clone());
        println!("{name}: applying {file}");
        git(&["apply", &abs.to_string_lossy()], &src).map_err(|e| format!("{e} (patch {file})"))?;
        applied.push(serde_json::json!({"name": file, "sha256": sha256(&p).map_err(|e| format!("error: {file}: {e}"))?}));
    }
    // The commit's own time stands in for "now" wherever a build stamps one.
    let epoch = git(&["log", "-1", "--format=%ct"], &src)?;
    println!("{name}: {} -j{jobs}", make.join(" "));
    let made = std::process::Command::new(&make[0])
        .args(&make[1..])
        .arg(format!("-j{jobs}"))
        .current_dir(&src)
        .env("SOURCE_DATE_EPOCH", epoch)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("error: {name}: the build failed ({e})"))?;
    if !made.status.success() {
        let err = String::from_utf8_lossy(&made.stderr);
        let tail: String = err.chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect();
        eprint!("{tail}");
        return Err(format!("error: {name}: the build failed (exit {})", made.status.code().unwrap_or(-1)));
    }
    let output = text("output");
    let built = src.join(&output);
    if !built.is_file() {
        return Err(format!("error: {name}: the build left no {output}"));
    }
    let io = |e: std::io::Error| format!("error: {name}: {e}");
    std::fs::create_dir_all(out).map_err(io)?;
    let so = out.join(&output);
    let part = so.with_file_name(format!("{output}.part"));
    std::fs::copy(&built, &part).map_err(io)?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
    }
    std::fs::rename(&part, &so).map_err(io)?; // a capture running now keeps the file it opened
    let licence = so.with_file_name(format!("{}.LICENSE", output.strip_suffix(".so").unwrap_or(&output)));
    std::fs::copy(src.join(text("licence_file")), licence).map_err(io)?;
    let digest = sha256(&so).map_err(io)?;
    let bytes = std::fs::metadata(&so).map_err(io)?.len();
    let mut rec = serde_json::json!({
        "core": name, "repo": text("repo"), "commit": head, "committed": text("committed"), "licence": text("licence"),
        "sha256": digest, "bytes": bytes, "built": crate::publish::today(), "make": make,
        "cc": compiler(&std::env::var("CC").unwrap_or_else(|_| "cc".into())),
        "cxx": compiler(&std::env::var("CXX").unwrap_or_else(|_| "c++".into())),
        "machine": std::env::consts::ARCH, "libc": libc_version(),
    });
    if !applied.is_empty() {
        rec["patches"] = applied.into();
    }
    std::fs::write(record_path(&so), crate::json::dumps(&rec, Some(1)) + "\n").map_err(io)?;
    println!("{name}: {} sha256 {}, {} bytes", so.display(), &digest[..16], crate::cli::commas(bytes));
    Ok(rec)
}

/// CWSDPMI, the DPMI host DJGPP games need (dos.CWSDPMI): release 7's zip, its hashes.
pub const CWSDPMI_URL: &str = "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7b.zip";
pub const CWSDPMI_ZIP_SHA256: &str = "deacda0488e1cdd7c4a9f32fab45662b34c0ed6b2d7d4d13bc07041b62004a8c";
pub const CWSDPMI_EXE: &str = "bin/CWSDPMI.EXE";
pub const CWSDPMI_DOC: &str = "bin/cwsdpmi.doc";
pub const CWSDPMI_SOURCE: &str = "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7s.zip";
/// Not a core: the name that fetches CWSDPMI alone.
pub const CWSDPMI: &str = "cwsdpmi";

/// CWSDPMI.EXE and its terms into the cores folder, from the pinned zip.
pub fn fetch_cwsdpmi(out: &Path) -> Result<(), Failed> {
    use crate::dos::{dpmi_host, DPMI_NAME};
    if dpmi_host(out).is_some() {
        println!("cwsdpmi: {} already there", out.join(DPMI_NAME).display());
        return Ok(());
    }
    println!("cwsdpmi: fetching {CWSDPMI_URL}");
    let data = crate::lists::fetch(CWSDPMI_URL).map_err(|e| format!("error: cwsdpmi: {e}"))?;
    if hex(&Sha256::digest(&data)) != CWSDPMI_ZIP_SHA256 {
        return Err(format!("error: cwsdpmi: {CWSDPMI_URL} isn't the pinned zip (sha256 differs)"));
    }
    let io = |e: std::io::Error| format!("error: cwsdpmi: {e}");
    std::fs::create_dir_all(out).map_err(io)?;
    let zip_path = out.join("csdpmi7b.zip.part");
    std::fs::write(&zip_path, &data).map_err(io)?;
    let read = (|| -> std::io::Result<(Vec<u8>, Vec<u8>)> {
        let mut z = crate::zip::Zip::open(&zip_path)?;
        let member = |z: &crate::zip::Zip, name: &str| {
            z.members.iter().find(|m| m.name == name).cloned().ok_or_else(|| std::io::Error::other(format!("no {name} in the zip")))
        };
        let (exe, doc) = (member(&z, CWSDPMI_EXE)?, member(&z, CWSDPMI_DOC)?);
        Ok((z.read(&exe)?, z.read(&doc)?))
    })();
    let _ = std::fs::remove_file(&zip_path);
    let (exe, doc) = read.map_err(io)?;
    if hex(&sha1::Sha1::digest(&exe)) != crate::dos::DPMI_SHA1 {
        return Err("error: cwsdpmi: the zip's CWSDPMI.EXE isn't the pinned one".into());
    }
    std::fs::write(out.join("CWSDPMI.DOC"), doc).map_err(io)?;
    let part = out.join(format!("{DPMI_NAME}.part"));
    std::fs::write(&part, &exe).map_err(io)?;
    std::fs::rename(&part, out.join(DPMI_NAME)).map_err(io)?;
    println!("cwsdpmi: {} ({} bytes); its source: {CWSDPMI_SOURCE}", out.join(DPMI_NAME).display(), crate::cli::commas(exe.len() as u64));
    Ok(())
}

/// Say which cores in `out` are built at their pins; 1 when one a system runs isn't.
pub fn check(out: &Path) -> i32 {
    let needed = used();
    let mut bad = 0;
    for (name, pin) in pin_order() {
        let so = out.join(pin.table["output"].as_str().unwrap_or(""));
        let state = if !so.is_file() {
            "missing".to_string()
        } else {
            let digest = sha256(&so).unwrap_or_default();
            match commit(&so, &digest) {
                Some(c) if c == pin.commit => "at its pin".to_string(),
                Some(c) => format!("built from {}, not the pinned {}", c.get(..12).unwrap_or(&c), &pin.commit[..12]),
                None => format!("no build record (sha256 {}): commit unknown", digest.get(..16).unwrap_or(&digest)),
            }
        };
        let need = needed.contains(&name);
        bad += i32::from(need && state != "at its pin");
        println!("{name:12} {state}{}", if need { "" } else { " (no system runs it yet)" });
    }
    let dpmi = crate::dos::dpmi_host(out).is_some();
    bad += i32::from(needed.iter().any(|n| n == "dosbox_pure") && !dpmi);
    println!("{:12} {} (for DJGPP games without it)", "cwsdpmi", if dpmi { "the pinned one" } else { "missing" });
    i32::from(bad > 0)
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
