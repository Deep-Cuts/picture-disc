//! The Satellaview's base cartridge, for a script that asks for it (docs/satellaview.md).

use std::collections::BTreeMap;
use std::path::Path;

use crate::run::{bios_dirs, copy_bios, Failure};
use crate::systems::System;

/// With the script option `bsx_town` on, put BS-X.bin where the core looks, so the pack is run
/// from the town as on the machine, and record its hash.
pub(super) fn base_cartridge(
    system: &System,
    options: &[(String, String)],
    here: &Path,
    hashes: &mut BTreeMap<String, String>,
) -> Result<(), Failure> {
    if system.id == "bsx" && options.iter().any(|(k, v)| k == "bsx_town" && v == "on") {
        hashes.insert("BS-X.bin".into(), copy_bios("BS-X.bin", &["BS-X.bin"], here, &bios_dirs(&[]))?);
    }
    Ok(())
}
