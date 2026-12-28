//! Disks that extend a cartridge game (`System.carts`), loaded with it.

use std::collections::BTreeMap;
use std::path::Path;

use crate::library;
use crate::run::{bios_dirs, copy_bios, Failure};
use crate::systems::System;

/// libretro's subsystem id for parallel-n64's cartridge and 64DD disk.
pub(super) const CART_AND_DISK: u32 = 0x0101;

type Cart = (&'static str, &'static str, &'static str, &'static str);

pub(super) fn cart_of(system: &System, sha1: &str) -> Option<&'static Cart> {
    system.carts.iter().find(|c| c.0 == sha1)
}

/// Put the drive's boot ROM of the disk's region where the system's own was copied.
pub(super) fn boot_rom(system: &System, sha1: &str, here: &Path, hashes: &mut BTreeMap<String, String>) -> Result<(), Failure> {
    let Some(&(.., boot)) = cart_of(system, sha1).filter(|c| !c.3.is_empty()) else { return Ok(()) };
    for (dest, _) in system.bios {
        hashes.insert((*dest).to_string(), copy_bios(dest, &[boot], here, &bios_dirs(&[]))?);
    }
    Ok(())
}

/// The cartridge a disk extends, from the library beside the disk's folder, checked by sha1.
pub(super) fn read_cart(disk: &Path, cart: &Cart) -> Result<Vec<u8>, Failure> {
    let root = disk.parent().and_then(Path::parent).ok_or_else(|| Failure::Other("ValueError: a disk outside a library".into()))?;
    let at = root.join(cart.2);
    let rom = std::fs::read(&at).map_err(|e| Failure::Other(format!("ValueError: no cartridge {}: {e}", at.display())))?;
    let got = library::sha1(&rom);
    if got != cart.1 {
        return Err(Failure::Other(format!("ValueError: {} is not the cartridge this disk needs (sha1 {got})", at.display())));
    }
    Ok(rom)
}

pub(super) fn missing_path(system: &System) -> Failure {
    Failure::Other(format!("ValueError: {} takes its disk as a file", system.name))
}
