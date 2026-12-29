//! BIOS file and support directory resolution for a child capture.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::json::object;
use crate::run::Failure;
use crate::systems::System;
use retro::CoreError;

/// Search directories for BIOS files: `extra`, `PICTURE_DISC_BIOS` (colon-separated), and
/// standard Switchyard ROM-volume BIOS folders when present.
pub fn bios_dirs(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = extra.to_vec();
    if let Ok(env) = std::env::var("PICTURE_DISC_BIOS") {
        dirs.extend(env.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    }
    if let Ok(roms) = std::env::var("YARD_VOLUME_ROMS") {
        let r = PathBuf::from(roms);
        // Prefer bios/ over library/BIOS/: bios/{Machines,Databases} is the newer 2021 blueMSX
        // set (931 KB msxromdb.xml, 63 Shared Roms), whereas library/BIOS/ is a stale 2016 copy.
        dirs.push(r.join("bios"));
        dirs.push(r.join("library/BIOS"));
        dirs.push(r.join("bios/Machines"));
        // RetroBIOS's tree, by maker and machine: the Amiga's Kickstarts and the Neo Geo's
        // aes.zip are there and nowhere above.
        dirs.push(r.join("bios-retrobios"));
    }
    if let Ok(work) = std::env::var("PICTURE_DISC_WORK") {
        dirs.push(PathBuf::from(work).join("bios"));
    }
    dirs
}

fn find_bios_file(dir: &Path, candidates: &[&str], depth: u8) -> Option<PathBuf> {
    // A candidate with a folder in it is that path below a search folder, and nothing else.
    if let Some(p) = candidates.iter().filter(|c| c.contains('/')).map(|c| dir.join(c)).find(|p| p.is_file()) {
        return Some(p);
    }
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.is_file() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if let Some(pos) = candidates.iter().position(|c| c.to_lowercase() == name) {
                found.push((pos, p));
            }
        } else if depth > 0 && p.is_dir() && !p.is_symlink() {
            subdirs.push(p);
        }
    }
    if let Some((_, p)) = found.into_iter().min_by_key(|(pos, _)| *pos) {
        return Some(p);
    }
    subdirs.sort();
    for sub in subdirs {
        if let Some(p) = find_bios_file(&sub, candidates, depth - 1) {
            return Some(p);
        }
    }
    None
}

/// Copy the first of `candidates` found in `dirs` to `here/dest`, returning its sha256.
pub fn copy_bios(dest: &str, candidates: &[&str], here: &Path, dirs: &[PathBuf]) -> Result<String, Failure> {
    let found = dirs.iter().filter(|d| d.is_dir()).find_map(|d| find_bios_file(d, candidates, 3));
    let Some(src) = found else {
        return Err(Failure::Core(CoreError(format!("missing BIOS {dest}; set PICTURE_DISC_BIOS"))));
    };
    let target = here.join(dest);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(Failure::io)?;
    }
    std::fs::copy(&src, &target).map_err(Failure::io)?;
    crate::cores::sha256(&target).map_err(Failure::io)
}

/// Copy any BIOS files and symlink any read-only BIOS directories required by `system` into
/// `here` (the core's system dir), returning destination path -> sha256. The machine recorded
/// is the one `options` asks for, or the system's own.
pub fn resolve_bios(
    system: &System,
    options: &[(String, String)],
    here: &Path,
    dirs: &[PathBuf],
) -> Result<BTreeMap<String, String>, Failure> {
    let mut hashes = BTreeMap::new();
    for (dest, candidates) in system.bios {
        hashes.insert((*dest).to_string(), copy_bios(dest, candidates, here, dirs)?);
    }
    for (dest, candidates) in system.optional_bios {
        let Some(src) = dirs.iter().filter(|d| d.is_dir()).find_map(|d| find_bios_file(d, candidates, 3)) else { continue };
        let target = here.join(dest);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(Failure::io)?;
        }
        std::fs::copy(&src, &target).map_err(Failure::io)?;
        let digest = crate::cores::sha256(&target).map_err(Failure::io)?;
        hashes.insert((*dest).to_string(), digest);
    }
    for dir_name in system.bios_dirs {
        let found = dirs.iter().map(|d| d.join(dir_name)).find(|p| p.is_dir());
        let Some(src) = found else {
            return Err(Failure::Core(CoreError(format!("missing BIOS directory {dir_name}; set PICTURE_DISC_BIOS"))));
        };
        let src = std::path::absolute(&src).unwrap_or(src);
        let target = here.join(dir_name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(Failure::io)?;
        }
        if target.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(&src, &target).map_err(Failure::io)?;
        }
        // Record the active machine's config/ROMs (and Databases/msxromdb.xml) in the recipe's
        // bios map without hashing all 200+ unused machine folders on every child spawn.
        if *dir_name == "Machines" {
            let asked = options.iter().find(|(k, _)| k == "bluemsx_msxtype").map(|(_, v)| v.as_str());
            if let Some(machine) = asked.or_else(|| system.options.iter().find(|(k, _)| *k == "bluemsx_msxtype").map(|(_, v)| *v)) {
                let ini = target.join(machine).join("config.ini");
                if !ini.is_file() {
                    return Err(Failure::Core(CoreError(format!("missing {dir_name}/{machine}/config.ini in {}", src.display()))));
                }
                hashes.insert(format!("{dir_name}/{machine}/config.ini"), crate::cores::sha256(&ini).map_err(Failure::io)?);
                if let Ok(text) = std::fs::read_to_string(&ini) {
                    for line in text.lines() {
                        if let Some(start) = line.find("\"Machines/") {
                            let rest = &line[start + 1..];
                            if let Some(end) = rest.find('"') {
                                let rel = &rest[..end];
                                let p = here.join(rel);
                                if p.is_file() {
                                    hashes.insert(rel.to_string(), crate::cores::sha256(&p).map_err(Failure::io)?);
                                }
                            }
                        }
                    }
                }
            }
        } else if *dir_name == "Databases" {
            let db = target.join("msxromdb.xml");
            if db.is_file() {
                hashes.insert(format!("{dir_name}/msxromdb.xml"), crate::cores::sha256(&db).map_err(Failure::io)?);
            }
        }
    }
    Ok(hashes)
}

pub(super) fn bios_value(hashes: &BTreeMap<String, String>) -> Value {
    if hashes.is_empty() {
        Value::Null
    } else {
        object(hashes.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::temp_dir;
    use crate::systems;

    #[test]
    fn bios_resolution_and_recipe() {
        let dir = temp_dir("pd-bios-test-").unwrap();
        let search = dir.join("search/sub");
        let here = dir.join("here");
        std::fs::create_dir_all(&search).unwrap();
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(search.join("SCPH1001.BIN"), b"psx-bios-bytes").unwrap();
        let psx = systems::get("psx").unwrap();
        let hashes = resolve_bios(psx, &[], &here, &[dir.join("search")]).unwrap();
        assert!(here.join("scph1001.bin").is_file());
        assert_eq!(hashes.len(), 1);
        assert_eq!(hashes["scph1001.bin"].len(), 64);
        assert!(bios_value(&hashes).is_object());
        assert_eq!(bios_value(&BTreeMap::new()), Value::Null);
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(resolve_bios(psx, &[], &here, &[empty]).is_err());
        assert!(resolve_bios(systems::get("nes").unwrap(), &[], &here, &[]).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // rime holds web pages saved under SegaBoot's name, in a folder searched first.
    #[test]
    fn a_bios_named_by_its_path_passes_over_the_same_name_elsewhere() {
        let dir = temp_dir("pd-bios-path-").unwrap();
        for (folder, text) in [("first/junk", "<html>"), ("second/Sega/Triforce", "SegaBoot")] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("segaboot.gcm"), text).unwrap();
        }
        let here = dir.join("here");
        copy_bios("segaboot.gcm", &["Sega/Triforce/segaboot.gcm"], &here, &[dir.join("first"), dir.join("second")]).unwrap();
        assert_eq!(std::fs::read(here.join("segaboot.gcm")).unwrap(), b"SegaBoot");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn optional_bios_goes_to_its_folder_or_is_skipped() {
        let dir = temp_dir("pd-bios-optional-").unwrap();
        let search = dir.join("search/fuse");
        let here = dir.join("here");
        std::fs::create_dir_all(&search).unwrap();
        std::fs::create_dir_all(&here).unwrap();
        let zx = systems::get("zx").unwrap();
        assert!(resolve_bios(zx, &[], &here, &[dir.join("search")]).unwrap().is_empty());
        std::fs::write(search.join("128p-0.rom"), b"pentagon").unwrap();
        let hashes = resolve_bios(zx, &[], &here, &[dir.join("search")]).unwrap();
        assert!(here.join("fuse/128p-0.rom").is_file());
        assert_eq!(hashes.keys().collect::<Vec<_>>(), ["fuse/128p-0.rom"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bios_dirs_are_symlinked_and_active_machine_is_hashed() {
        let dir = temp_dir("pd-bios-dirs-").unwrap();
        let search = dir.join("search");
        let here = dir.join("here");
        std::fs::create_dir_all(search.join("Machines/MSX")).unwrap();
        std::fs::create_dir_all(search.join("Machines/Shared Roms")).unwrap();
        std::fs::create_dir_all(search.join("Databases")).unwrap();
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(search.join("Machines/Shared Roms/MSX.rom"), b"msx-rom").unwrap();
        std::fs::write(search.join("Machines/MSX/config.ini"), "0 0 0 0 0 \"Machines/Shared Roms/MSX.rom\" \"\"\n").unwrap();
        std::fs::write(search.join("Databases/msxromdb.xml"), b"<softwaredb/>").unwrap();
        let msx = systems::get("msx").unwrap();
        let hashes = resolve_bios(msx, &[], &here, &[search]).unwrap();
        assert!(here.join("Machines").symlink_metadata().unwrap().file_type().is_symlink());
        assert!(here.join("Databases").symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            hashes.keys().collect::<Vec<_>>(),
            ["Databases/msxromdb.xml", "Machines/MSX/config.ini", "Machines/Shared Roms/MSX.rom"]
        );
        // A search's other machine is the one recorded.
        let newer = dir.join("search/Machines/MSX2");
        std::fs::create_dir_all(&newer).unwrap();
        std::fs::write(newer.join("config.ini"), "").unwrap();
        let asked = [("bluemsx_msxtype".to_string(), "MSX2".to_string())];
        let hashes = resolve_bios(msx, &asked, &here, &[dir.join("search")]).unwrap();
        assert!(hashes.contains_key("Machines/MSX2/config.ini") && !hashes.contains_key("Machines/MSX/config.ini"));
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(resolve_bios(msx, &[], &here, &[empty]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
